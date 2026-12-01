//! edit-range-tool: a range of time across tracks instead of clips. Property: an operation on a range is two splits at its ends and the operation on what
//! lies between them, to the bit, as one step; what is on other tracks stays; what is copied is not cut; speed and effects of a range.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(25, 1);
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn to(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}
/// Two picture tracks and two sound tracks of clips with and without gaps; what is on V1 is linked to what is on A1; some tracks are locked.
fn project(rng: &mut Rng) -> Project {
    let mut p = Project { next_id: 5000, ..Default::default() };
    let info = MediaInfo { duration: Time::SECOND * 3600, video: vec![VideoStream { width: 1920, height: 1080, rate: R, duration: Time::SECOND * 3600, ..Default::default() }], audio: vec![AudioStream { channels: 2, sample_rate: 48000, ..Default::default() }], ..Default::default() };
    let m = p.add_media(MediaItem { name: "a.mov".into(), path: "/nowhere/a.mov".into(), info, ..Default::default() });
    let mut track = |p: &mut Project, kind: TrackKind, base: u64, linked: bool, locked: bool| {
        let (mut t, mut clips, mut k) = (0i64, vec![], 0u64);
        while k < 6 {
            t += [0, 0, 7][rng.to(3) as usize];
            let dur = 10 + rng.to(30) as i64;
            let c = Clip {
                id: base + k,
                name: format!("c{}", base + k),
                kind: ClipKind::Media,
                media: m,
                link: if linked { 4000 + k } else { 0 },
                start: R.from_frame(t),
                dur: R.from_frame(dur),
                src_in: R.from_frame(1000 * (k as i64 + 1)),
                label: LabelColor::Blue,
                ..Default::default()
            };
            clips.push(Arc::new(c));
            t += dur;
            k += 1;
        }
        let _ = p;
        Track { id: base + 90, kind, clips, locked, target: true, ..Default::default() }
    };
    let v1 = track(&mut p, TrackKind::Video, 100, true, false);
    let v2 = track(&mut p, TrackKind::Video, 200, false, false);
    // the sound of V1 lies as it does
    let mut a1 = v1.clone();
    (a1.id, a1.kind) = (390, TrackKind::Audio);
    a1.clips = v1.clips.iter().map(|c| Arc::new(Clip { id: c.id + 200, ..Clip::clone(c) })).collect();
    let a2 = track(&mut p, TrackKind::Audio, 400, false, true);
    let seq = Sequence { name: "T".into(), rate: R, width: 1920, height: 1080, video: vec![Arc::new(v1), Arc::new(v2)], audio: vec![Arc::new(a1), Arc::new(a2)], ..Default::default() };
    let id = p.add_sequence(seq);
    p.active_sequence = id;
    p
}
fn app(p: &Project) -> Arc<App> {
    App::new(Engine::with(Document::new(p.clone())))
}
fn ok(a: &App, tool: &str, x: Value) -> Value {
    a.call(&Ctx::none(), tool, x.clone()).unwrap_or_else(|e| panic!("{tool} {x}: {e:#}")).json
}
fn no(a: &App, tool: &str, x: Value) -> String {
    match a.call(&Ctx::none(), tool, x.clone()) {
        Ok(o) => panic!("{tool} {x}: {}", o.json),
        Err(e) => format!("{e:#}"),
    }
}
fn seq(a: &App) -> SequenceRef {
    a.project().active().unwrap().clone()
}
/// Operations, what else they take, and whether they need something on the clipboard.
fn ops() -> Vec<(&'static str, Value, bool)> {
    vec![
        ("split", json!({}), false),
        ("delete", json!({}), false),
        ("ripple_delete", json!({}), false),
        ("cut", json!({}), false),
        ("copy", json!({}), false),
        ("move", json!({"dt": "300f"}), false),
        ("move", json!({"dt": "3f", "mode": "insert"}), false),
        ("nudge", json!({"dt": "2f"}), false),
        ("duplicate", json!({"dt": "400f"}), false),
        ("enable", json!({}), false),
        ("disable", json!({}), false),
        ("unlink", json!({}), false),
        ("rename", json!({"name": "part"}), false),
        ("label", json!({"value": "pink"}), false),
        ("remove_attributes", json!({"what": ["composite"]}), false),
        ("paste_attributes", json!({"what": ["composite"]}), true),
    ]
}
fn merged(a: Value, b: &Value) -> Value {
    let mut a = a;
    a.as_object_mut().unwrap().extend(b.as_object().unwrap().clone());
    a
}
#[test]
fn a_range_is_two_splits_and_the_operation() {
    let mut rng = Rng(0x51f1_5e9d);
    let (mut done, mut refused) = (0, 0);
    for _ in 0..24 {
        let p = project(&mut rng);
        let from = rng.to(120) as i64;
        let to = from + 1 + rng.to(90) as i64;
        let tracks = [json!(null), json!(["V1"]), json!(["V2"]), json!(["V1", "A1"]), json!(["V1", "V2", "A1"])][rng.to(5) as usize].clone();
        let linked = [None, Some(true), Some(false)][rng.to(3) as usize];
        for (op, extra, clipboard) in ops() {
            let what = format!("{op} {extra} {from}..{to} {tracks} linked {linked:?}");
            let (a, b) = (app(&p), app(&p));
            if clipboard {
                for x in [&a, &b] {
                    ok(x, "param_set", json!({"target": "clip:205", "values": {"opacity": 40}}));
                    ok(x, "edit", json!({"op": "copy", "clips": ["clip:205"], "linked": false}));
                }
            }
            let before = a.engine.doc.position().0;
            let mut x = merged(json!({"op": op, "from": format!("{from}f"), "to": format!("{to}f")}), &extra);
            if !tracks.is_null() {
                x["tracks"] = tracks.clone();
            }
            if let Some(l) = linked {
                x["linked"] = json!(l);
            }
            let ra = a.call(&Ctx::none(), "edit", x.clone());
            // by hand: what is named by itself is taken by itself, unless it is said otherwise
            let l = linked.unwrap_or(tracks.is_null());
            for t in [from, to] {
                let mut y = json!({"op": "split", "at": format!("{t}f"), "linked": l});
                if !tracks.is_null() {
                    y["tracks"] = tracks.clone();
                }
                // (beside everything there is nothing to split)
                let _ = b.call(&Ctx::none(), "edit", y);
            }
            let s = seq(&b);
            let on = |t: &Track| match tracks.as_array() {
                Some(v) => v.iter().any(|n| n.as_str() == Some(&s.track_label(t.id))),
                None => !t.locked,
            };
            let inside: Vec<String> = s.tracks().filter(|t| on(t)).flat_map(|t| &t.clips).filter(|c| c.start >= R.from_frame(from) && c.end() <= R.from_frame(to)).map(|c| format!("clip:{}", c.id)).collect();
            if inside.is_empty() {
                assert!(ra.err().unwrap().to_string().contains("nothing lies"), "{what}");
                continue;
            }
            let rb = match op {
                "split" => Ok(json!({"clips": inside})),
                _ => b.call(&Ctx::none(), "edit", merged(json!({"op": op, "clips": inside, "linked": l}), &extra)).map(|o| o.json),
            };
            match (ra, rb) {
                (Ok(ra), Ok(rb)) => {
                    if op == "copy" {
                        assert!(seq(&a).tracks().zip(p.active().unwrap().tracks()).all(|(x, y)| x.clips == y.clips), "{what}: what is copied is not cut");
                        assert_eq!(a.engine.doc.position().0, before, "{what}");
                        // and what is pasted is the same
                        for x in [&a, &b] {
                            ok(x, "edit", json!({"op": "paste", "at": "900f", "dtrack": 0}));
                        }
                        let tail = |x: &App| seq(x).tracks().map(|t| t.clips.iter().filter(|c| c.start >= R.from_frame(900)).map(|c| (c.start, c.dur, c.src_in, c.name.clone())).collect::<Vec<_>>()).collect::<Vec<_>>();
                        assert_eq!(tail(&a), tail(&b), "{what}");
                        assert!(tail(&a).iter().any(|t| !t.is_empty()), "{what}");
                    } else {
                        for (x, y) in seq(&a).tracks().zip(seq(&b).tracks()) {
                            assert_eq!(x.clips, y.clips, "{what}");
                        }
                        let changed = seq(&a).tracks().zip(p.active().unwrap().tracks()).any(|(x, y)| x.clips != y.clips);
                        if !clipboard {
                            assert_eq!(a.engine.doc.position().0, before + changed as usize, "{what}: one step");
                        }
                        if op == "cut" {
                            assert!(a.clipboard()["clips"] == b.clipboard()["clips"] && a.clipboard()["clips"].as_array().is_some_and(|v| !v.is_empty()), "{what}");
                        }
                        if op == "split" {
                            assert_eq!(ra.json["clips"], rb["clips"], "{what}");
                        }
                        if matches!(op, "enable" | "label" | "rename") {
                            assert_eq!(ra.json["clips"], json!(inside), "{what}");
                        }
                        if changed && !clipboard {
                            assert!(a.engine.doc.undo());
                        }
                        assert!(seq(&a).tracks().zip(p.active().unwrap().tracks()).all(|(x, y)| clipboard || x.clips == y.clips), "{what}");
                    }
                    done += 1;
                }
                (Err(x), Err(y)) => {
                    // (refused for the same reason; nothing is left behind)
                    assert_eq!(format!("{x:#}").split(':').next(), format!("{y:#}").split(':').next(), "{what}");
                    assert!(seq(&a).tracks().zip(p.active().unwrap().tracks()).all(|(x, y)| clipboard || x.clips == y.clips), "{what}: a refused one leaves no cuts");
                    refused += 1;
                }
                (x, y) => panic!("{what}: {:?} against {:?}", x.map(|o| o.json), y),
            }
        }
    }
    assert!(done > 250, "{done} {refused}");
}
#[test]
fn speed_and_effects_of_a_range() {
    let mut rng = Rng(7);
    let mut p = project(&mut rng);
    let sid = p.active_sequence;
    for t in &mut p.seq_mut(sid).unwrap().video {
        for c in &mut Arc::make_mut(t).clips {
            let c = Arc::make_mut(c);
            (c.kind, c.media, c.generator) = (ClipKind::Generator, 0, "solid".into());
        }
    }
    let a = app(&p);
    let c = seq(&a).clip(201).unwrap().clone();
    let (f, t) = (c.start + R.from_frame(2), c.end() - R.from_frame(3));
    let range = json!({"from": f.secs(), "to": t.secs(), "tracks": ["V2"]});
    let before = a.engine.doc.position().0;
    let o = ok(&a, "batch", json!({"ops": [
        {"tool": "edit", "args": merged(json!({"op": "split"}), &range)},
        {"tool": "fx", "args": {"op": "add", "target": "$0.clips.0", "type": "gaussian_blur"}},
        {"tool": "param_set", "args": {"targets": "$0.clips", "values": {"opacity": 50}}},
    ]}));
    assert_eq!(a.engine.doc.position().0, before + 1, "{o}");
    let s = seq(&a);
    let (k, mine): (_, Vec<ClipRef>) = (s.video[1].clone(), s.video[1].clips.iter().filter(|c| !c.fx.is_empty()).cloned().collect());
    assert!(mine.len() == 1 && mine[0].start == f && mine[0].end() == t, "{mine:?}");
    assert_eq!(k.clips.len(), 8, "cut at both ends");
    assert!(s.video[0].clips == p.active().unwrap().video[0].clips, "the other track stays");
    // its speed
    let a = app(&project(&mut Rng(7)));
    let c = seq(&a).clip(201).unwrap().clone();
    let (f, t) = (c.start + R.from_frame(2), c.end() - R.from_frame(3));
    let o = ok(&a, "edit", json!({"op": "split", "from": f.secs(), "to": t.secs(), "tracks": ["V2"]}));
    let id = o["clips"][0].clone();
    ok(&a, "speed", json!({"op": "set", "clips": [id], "speed": 2.0}));
    let x = seq(&a).clip(id.as_str().unwrap().trim_start_matches("clip:").parse().unwrap()).unwrap().clone();
    assert!((x.speed - 2.0).abs() < 1e-9 && x.start == f);
}
#[test]
fn a_range_is_looked_at_and_refused() {
    let p = project(&mut Rng(99));
    let a = app(&p);
    let s = seq(&a);
    let (c, d) = (s.clip(101).unwrap().clone(), s.clip(103).unwrap().clone());
    let (f, t) = (c.start + R.from_frame(1), d.end());
    let rev = a.engine.doc.revision();
    let o = ok(&a, "select", json!({"from": f.secs(), "to": t.secs(), "tracks": ["V1"]}));
    assert_eq!(a.engine.doc.revision(), rev);
    let v = o["range"].as_array().unwrap();
    assert!(o["count"] == 3 && v.len() == 3, "{o}");
    let sec = |x: &Value| x["seconds"].as_f64().or(x["s"].as_f64()).unwrap_or_else(|| panic!("{x}"));
    assert!((sec(&v[0]["from"]) - f.secs()).abs() < 1e-6 && (sec(&v[0]["to"]) - c.end().secs()).abs() < 1e-6 && v[0]["whole"].is_null(), "{o}");
    assert!(v[1]["whole"] == true && v[2]["whole"] == true && (sec(&v[2]["to"]) - t.secs()).abs() < 1e-6, "{o}");
    // none named: all that can be edited
    let o = ok(&a, "select", json!({"from": 0, "to": "end"}));
    let labels: std::collections::BTreeSet<&str> = o["range"].as_array().unwrap().iter().map(|x| x["track"].as_str().unwrap()).collect();
    assert_eq!(labels.into_iter().collect::<Vec<_>>(), ["A1", "V1", "V2"], "A2 is locked");
    let o = ok(&a, "select", json!({"from": 0, "to": "end", "tracks": ["A2"]}));
    assert_eq!(o["count"], 6, "a locked one can be looked at");
    for (x, why) in [
        (json!({"op": "delete", "from": "5f", "to": "3f"}), "from"),
        (json!({"op": "delete", "from": "5f"}), "'to'"),
        (json!({"op": "delete", "to": "5f", "clips": ["clip:101"]}), "of a range"),
        (json!({"op": "delete", "tracks": ["V1"], "clips": ["clip:101"]}), "of a range"),
        (json!({"op": "delete", "from": 0, "to": "20f", "clips": ["clip:101"]}), "not both"),
        (json!({"op": "split", "from": 0, "to": "20f", "at": "3f"}), "not both"),
        (json!({"op": "join", "from": 0, "to": "20f"}), "does not take from"),
        (json!({"op": "delete", "from": 0, "to": "20f", "tracks": ["A2"]}), "locked"),
        (json!({"op": "move", "from": 0, "to": "20f"}), "dt"),
    ] {
        let e = no(&a, "edit", x.clone());
        assert!(e.contains(why), "{x}: {e}");
    }
    for (x, why) in [(json!({"from": 0}), "'to'"), (json!({"from": 0, "to": "9f", "clips": ["clip:101"]}), "not both"), (json!({"from": "9f", "to": "9f"}), "from"), (json!({"tracks": ["V1"]}), "'from'")] {
        let e = no(&a, "select", x.clone());
        assert!(e.contains(why), "{x}: {e}");
    }
    assert!(seq(&a).tracks().zip(s.tracks()).all(|(x, y)| x.clips == y.clips) && a.engine.doc.revision() == rev);
    // a hole
    let c = s.clip(203).unwrap().clone();
    ok(&a, "edit", json!({"op": "delete", "clips": ["clip:203"]}));
    let rev = a.engine.doc.revision();
    for (op, extra, _) in ops() {
        let e = no(&a, "edit", merged(json!({"op": op, "from": c.start.secs(), "to": c.end().secs(), "tracks": ["V2"]}), &extra));
        assert!(e.contains("nothing lies in this range"), "{op}: {e}");
    }
    assert_eq!(a.engine.doc.revision(), rev);
}
