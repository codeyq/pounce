//! What the first agent stumbled over , one test per item, each on the smallest project that shows it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

/// 25 fps, 64 x 64: a grey generator clip c (frames 10 to 60) on V1; a clip s with a media source on V2; A1 and A2.
struct Kit {
    app: Arc<App>,
    c: Id,
    s: Id,
}
fn kit() -> Kit {
    let r = FrameRate::new(25, 1);
    let mut p = Project::default();
    let dur = Time::SECOND * 60;
    let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
    let m = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info: MediaInfo { duration: dur, video: vec![v], ..Default::default() }, ..Default::default() });
    let mut g = ParamSet::default();
    let solid = schemas::generator("solid").unwrap();
    g.set_json(solid, solid.defs.iter().find(|d| d.ty == ParamType::Color).unwrap().id, &json!("#808080"), None).unwrap();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), gen_params: g, start: r.from_frame(10), dur: r.from_frame(50), ..Default::default() };
    let s = Clip { id: p.new_id(), media: m, start: r.from_frame(10), dur: r.from_frame(50), src_in: Time::SECOND / 2, enabled: false, ..Default::default() };
    let (cid, sid) = (c.id, s.id);
    let mut track = |kind, clips: Vec<Clip>| Arc::new(Track { id: p.new_id(), kind, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() });
    let video = vec![track(TrackKind::Video, vec![c]), track(TrackKind::Video, vec![s])];
    let audio = vec![track(TrackKind::Audio, vec![]), track(TrackKind::Audio, vec![])];
    let id = p.add_sequence(Sequence { name: "one".into(), rate: r, width: 64, height: 64, video, audio, ..Default::default() });
    p.add_sequence(Sequence { name: "two".into(), rate: FrameRate::new(50, 1), width: 128, height: 64, ..Default::default() });
    p.active_sequence = id;
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    Kit { app, c: cid, s: sid }
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<pn_commands::Out> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a))
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
    }
    fn no(&self, tool: &str, a: Value) -> String {
        match self.run(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} was accepted: {}", o.json),
            Err(e) => format!("{e:#}"),
        }
    }
    /// (picture, result)
    fn shot(&self, a: Value) -> (Vec<u8>, Value) {
        let mut o = self.run("frame_get", a).unwrap();
        (o.images.pop().map(|i| i.bytes).unwrap_or_default(), o.json)
    }
}
/// Pixels of an encoded picture; the files differ by the time their colour profile was made.
fn pixels(png: &[u8]) -> Vec<[f32; 4]> {
    let f = std::env::temp_dir().join(format!("pn-agent-px-{}-{:?}.png", std::process::id(), std::thread::current().id()));
    std::fs::write(&f, png).unwrap();
    let px = pn_media::load_image(&f).unwrap().px;
    std::fs::remove_file(&f).unwrap();
    px
}
#[test]
fn item_4_speed_is_a_factor_everywhere() {
    let k = kit();
    k.ok("edit", json!({"op": "delete", "clips": [format!("clip:{}", k.c)]}));
    k.ok("param_set", json!({"target": format!("clip:{}", k.s), "values": {"speed": 2}}));
    assert_eq!(k.app.project().active().unwrap().clip(k.s).unwrap().speed, 2.0);
    let g = k.ok("param_get", json!({"target": format!("clip:{}", k.s), "params": ["speed"], "all": true}));
    assert!(g.to_string().contains("\"value\":2"), "{g}");
    k.ok("speed", json!({"op": "set", "clips": [format!("clip:{}", k.s)], "speed": 0.5}));
    assert_eq!(k.app.project().active().unwrap().clip(k.s).unwrap().speed, 0.5);
    k.ok("param_set", json!({"target": format!("clip:{}", k.s), "values": {"speed": "150 %"}}));
    assert_eq!(k.app.project().active().unwrap().clip(k.s).unwrap().speed, 1.5);
    assert!(k.no("param_set", json!({"target": format!("clip:{}", k.s), "values": {"speed": 200000}})).contains("0.01 and 100"));
}
#[test]
fn item_5_duck_source_is_a_track() {
    let k = kit();
    let src = |i: usize| { let s = k.app.project().active().unwrap().clone(); pn_model::duck::place(&s, &s.audio[i]) };
    k.ok("param_set", json!({"target": "track:A1", "values": {"duck_source": "A2"}}));
    assert_eq!(src(0), Some(1));
    let id = k.app.project().active().unwrap().audio[0].id;
    k.ok("param_set", json!({"target": "track:A2", "values": {"duck_source": format!("track:{id}")}}));
    assert_eq!(src(1), Some(0));
    for bad in [json!(56), json!("A7"), json!("V1")] {
        assert!(k.no("param_set", json!({"target": "track:A1", "values": {"duck_source": bad}})).contains("A1"), "{bad}");
    }
    let g = k.ok("param_get", json!({"target": "track:A2", "params": ["duck_source"]}));
    assert!(g.to_string().contains("\"A1\""), "{g}");
}
#[test]
fn item_6_keys_say_where_they_are() {
    let k = kit();
    let c = format!("clip:{}", k.s);
    let r = k.ok("param_set", json!({"target": c, "values": {"opacity": {"keys": [{"at": format!("{c}.start"), "v": 0}, {"at": "1s", "v": 100}]}}}));
    assert!(r["warnings"].is_null(), "{r}");
    let clip = k.app.project().active().unwrap().clip(k.s).cloned().unwrap();
    let keys = clip.video.keys("opacity").unwrap();
    assert_eq!((keys[0].t, keys[1].t), (clip.local_time(clip.start), clip.local_time(Time::SECOND)));
    let r = k.ok("param_set", json!({"target": c, "values": {"opacity": {"keys": [{"t": 0, "v": 0}, {"t": 99, "v": 100}]}}}));
    assert!(r["warnings"][0].as_str().unwrap().contains("1 of 2 keys"), "{r}");
    assert!(k.no("param_set", json!({"target": c, "values": {"opacity": {"keys": [{"t": 0, "at": "1s", "v": 0}]}}})).contains("not both"));
}
#[test]
fn item_7_a_draft_shows_its_group_grades() {
    let k = kit();
    let c = format!("clip:{}", k.c);
    let g = k.ok("grade_group", json!({"op": "add", "clips": [c], "name": "look"}));
    let group = g["group"].as_str().map(str::to_string).or(g["group"].as_u64().map(|i| format!("group:{i}"))).unwrap_or_else(|| panic!("{g}"));
    let gid: Id = group.trim_start_matches("group:").parse().unwrap();
    k.ok("grade_node", json!({"op": "add", "clip": format!("group:{gid}")}));
    let node = k.app.project().groups.iter().find(|x| x.id == gid).unwrap().post.iter().chain(k.app.project().groups.iter().find(|x| x.id == gid).unwrap().pre.iter()).flat_map(|g| &g.nodes).last().unwrap().id;
    let frame = json!({"op": "frame", "at": ["1s"], "width": 64, "format": "png"});
    let plain = pixels(&k.shot(frame.clone()).0);
    let ops = |x: f64| json!({"dry_run": true, "ops": [{"tool": "param_set", "args": {"target": format!("node:{gid}/{node}"), "values": {"exposure": x}}}, {"tool": "frame_get", "args": frame}]});
    let a = pixels(&k.run("batch", ops(2.0)).unwrap().images.pop().unwrap().bytes);
    let b = pixels(&k.run("batch", ops(-2.0)).unwrap().images.pop().unwrap().bytes);
    let mid = |v: &[[f32; 4]]| v[v.len() / 2 + 32][1];
    assert!(mid(&a) > mid(&plain) + 0.05 && mid(&b) < mid(&plain) - 0.05, "two looks in drafts: {} and {}, plain {}", mid(&a), mid(&b), mid(&plain));
    assert!(pixels(&k.shot(frame).0) == plain, "a dry run leaves the project alone");
}
#[test]
fn item_9_frame_get_drops_nothing() {
    let k = kit();
    let (_, r) = k.shot(json!({"op": "before_after", "at": ["12f", "20f", "30f"], "width": 256}));
    assert_eq!((r["frames"].as_array().unwrap().len(), r["size"][0].as_u64() < r["size"][1].as_u64()), (3, true), "three pairs below each other: {r}");
    let dir = std::env::temp_dir().join(format!("pn-agent-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for op in ["grid", "contact_sheet", "before_after"] {
        let f = dir.join(format!("{op}.png"));
        // what is for the other one is refused
        let mut a = json!({"op": op, "width": 256, "path": f, "overwrite": true});
        let (own, other) = if op == "contact_sheet" { ("count", "at") } else { ("at", "count") };
        let value = |k: &str| if k == "at" { json!(["12f", "20f", "30f"]) } else { json!(4) };
        a[own] = value(own);
        let mut both = a.clone();
        both[other] = value(other);
        assert!(k.no("frame_save", both).contains(&format!("does not take {other}")));
        let r = k.ok("frame_save", a);
        let img = pn_media::load_image(&f).unwrap();
        assert_eq!((img.w as u64, img.h as u64), (r["size"][0].as_u64().unwrap(), r["size"][1].as_u64().unwrap()), "{op}: the sheet itself is saved");
    }
    let f = dir.join("one.png");
    k.ok("frame_save", json!({"op": "frame", "at": ["12f"], "path": f, "overwrite": true}));
    assert_eq!(pn_media::load_image(&f).unwrap().w, 64, "one frame at the size of the timeline");
    assert!(k.no("frame_get", json!({"op": "frame", "at": ["500"]})).contains("beyond the end"));
    assert!(k.no("scope_read", json!({"at": ["500"]})).contains("beyond the end"));
    k.ok("frame_get", json!({"op": "frame", "at": ["end"], "width": 64}));
    std::fs::remove_dir_all(&dir).unwrap();
}
#[test]
fn small_ones() {
    let k = kit();
    // S10: the timeline that was asked for
    let g = k.ok("project_settings", json!({"op": "get", "timeline": "two"}));
    assert_eq!((g["timeline"]["name"].as_str(), g["timeline"]["size"][0].as_u64()), (Some("two"), Some(128)), "{g}");
    assert!(k.no("project_settings", json!({"op": "get", "timeline": "three"})).contains("three"));
    // S11: nothing means nothing
    k.ok("marker", json!({"op": "add", "at": "1s"}));
    assert!(k.no("history", json!({"op": "undo", "count": 0})).contains("1 to 1000"));
    assert_eq!(k.app.project().active().unwrap().markers.len(), 1);
    // S17: the address of something else
    assert!(k.no("media_get", json!({"ids": [format!("clip:{}", k.c)]})).contains("not a media"));
    // masks are files: a batch could not bring them back
    assert!(k.no("batch", json!({"ops": [{"tool": "mask", "args": {"op": "remove", "files": ["x.pnmask"]}}]})).contains("cannot run inside a batch"));
}

/// A picture with its sound (25 fps, 100 frames from frame 0, media of 1500 frames), a second clip behind both, and a clip on A2 with a gap.
fn pair(k: &Kit) -> (Id, Id, Id) {
    let r = FrameRate::new(25, 1);
    let d = &k.app.engine.doc;
    let mut p = (*d.snapshot()).clone();
    let dur = Time::SECOND * 60;
    let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
    let a = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
    let m = p.add_media(MediaItem { name: "av".into(), path: "/av".into(), offline: true, info: MediaInfo { duration: dur, video: vec![v], audio: vec![a], ..Default::default() }, ..Default::default() });
    let sid = p.active_sequence;
    let q = p.seq(sid).unwrap().clone();
    let (tv, ta, tb) = (q.video[0].id, q.audio[0].id, q.audio[1].id);
    p.track_mut(sid, tv).unwrap().clips.clear();
    let link = p.new_id();
    let put = |p: &mut Project, t: Id, at: i64, n: i64, link: Id| {
        let c = Clip { id: p.new_id(), media: m, link, start: r.from_frame(at), dur: r.from_frame(n), src_in: r.from_frame(200), name: "av".into(), ..Default::default() };
        let id = c.id;
        p.track_mut(sid, t).unwrap().clips.push(Arc::new(c));
        id
    };
    let (pic, snd) = (put(&mut p, tv, 0, 100, link), put(&mut p, ta, 0, 100, link));
    let next = put(&mut p, tv, 100, 50, 0);
    put(&mut p, tb, 25, 50, 0);
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    d.reset(p);
    (pic, snd, next)
}
fn seq(k: &Kit) -> SequenceRef {
    k.app.project().active().cloned().unwrap()
}
/// Item 8 and D: every kind of edit says what it changed, with the values before and after.
#[test]
fn item_8_every_edit_says_what_changed() {
    let k = kit();
    let (pic, snd, _) = pair(&k);
    let c = format!("clip:{pic}");
    let node = k.ok("grade_node", json!({"op": "add", "clip": c}))["node"].as_u64().unwrap();
    let g = k.ok("grade_group", json!({"op": "add", "clips": [c], "name": "look"}));
    let group = k.app.project().groups[0].id;
    for (tool, a, says) in [
        ("param_set", json!({"target": c, "values": {"opacity": 50}}), "opacity 100→50"),
        ("param_set", json!({"target": format!("node:{pic}/{node}"), "values": {"exposure": 0.5}}), "exposure 0→0.5"),
        ("param_set", json!({"target": "track:A1", "values": {"volume": -6}}), "A1 volume 0→-6 dB"),
        ("param_set", json!({"target": "track:A1", "values": {"duck_on": true, "duck_source": "A2"}}), "duck_on false→true"),
        ("param_set", json!({"target": "master", "values": {"volume": -3}}), "master volume 0→-3 dB"),
        ("track", json!({"op": "set", "track": "A1", "values": {"name": "Voice", "locked": true}}), "locked"),
        ("track", json!({"op": "set", "track": "A1", "values": {"locked": false}}), "unlocked"),
        ("speed", json!({"op": "quality", "clips": [c], "mode": "blend"}), "quality nearest→blend"),
        ("edit", json!({"op": "label", "clips": [c], "value": "blue"}), "label none→blue"),
        ("edit", json!({"op": "label", "clips": [c], "label": "green"}), "label blue→green"),
        ("grade_group", json!({"op": "grade", "group": format!("group:{group}"), "side": "before"}), "before: grade added"),
        ("project_settings", json!({"op": "set", "values": {"timeline_size": [128, 64]}}), "size 64x64→128x64"),
        ("marker", json!({"op": "add", "at": "10f", "name": "here"}), "10f here"),
        ("speed", json!({"op": "set", "clips": [c], "speed": 2}), "speed 1→2"),
    ] {
        let o = k.ok(tool, a.clone());
        assert!(o["diff"].to_string().contains(says), "{tool} {a}: {}", o["diff"]);
        assert!(!o["diff"].as_object().unwrap().is_empty());
    }
    // A: a group is read by the address that its nodes are made with
    let o = k.ok("grade", json!({"op": "get", "clip": format!("group:{group}")}));
    assert!(o["grades"][0]["side"] == "before" && o["grades"][0]["nodes"][0]["address"].as_str().unwrap().starts_with(&format!("node:{group}/")), "{o}");
    let _ = (snd, g);
}
/// Item 11, M3: a length on the timeline is kept to the frame, whatever the rate of the source.
#[test]
fn item_11_exact_lengths() {
    let k = kit();
    let d = &k.app.engine.doc;
    let mut p = (*d.snapshot()).clone();
    let (r, dur) = (FrameRate::new(24000, 1001), Time::SECOND * 60);
    let v = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1400, duration: dur, par: 1.0, ..Default::default() };
    let m = p.add_media(MediaItem { name: "slow".into(), path: "/slow".into(), offline: true, info: MediaInfo { duration: dur, video: vec![v], ..Default::default() }, ..Default::default() });
    let sid = p.sequences.values().find(|s| s.name == "two").unwrap().id;
    p.active_sequence = sid;
    d.reset(p);
    k.ok("track", json!({"op": "add", "kind": "video"}));
    // 50 fps timeline, 23.976 fps media
    for n in [207, 138, 1, 2, 101] {
        for s in [json!({"media": format!("media:{m}"), "in": "2s", "duration": format!("{n}f")}), json!({"media": format!("media:{m}"), "in": "2s", "dur": format!("{n}f"), "speed": 0.5})] {
            let o = k.ok("place", json!({"source": s, "mode": "append", "dry_run": true}));
            assert_eq!(o["end"]["f"].as_i64().unwrap() - o["start"]["f"].as_i64().unwrap(), n, "{s}");
        }
    }
    // one after another, each with its own length; the batch address of the result
    let src = |n: &str| json!({"media": format!("media:{m}"), "in": "1s", "duration": n});
    let o = k.ok("place", json!({"sources": [src("33f"), src("77f")], "mode": "append"}));
    assert_eq!((&o["placed"][0]["end"]["f"], &o["placed"][1]["end"]["f"]), (&json!(33), &json!(110)), "{o}");
    let o = k.ok("batch", json!({"ops": [{"tool": "place", "args": {"source": src("10f")}}, {"tool": "edit", "args": {"op": "rename", "clips": ["$0.video.0"], "name": "named"}}]}));
    assert!(seq(&k).video[0].clips.iter().any(|c| c.name == "named"), "{o}");
    let e = k.no("place", json!({"source": {"media": format!("media:{m}"), "in": "1s", "out": "2s", "duration": "10f"}}));
    assert!(e.contains("leave one out"), "{e}");
}
#[test]
fn s12_one_way_to_write_a_key() {
    let k = kit();
    let t = format!("clip:{}", k.c);
    let mut seen = vec![];
    for (i, v) in [json!(50), json!({"v": 50}), json!("50 %")].into_iter().enumerate() {
        k.ok("keyframe", json!({"op": "add", "target": t, "param": "opacity", "at": format!("{}f", 20 + i), "value": v}));
    }
    k.ok("keyframe", json!({"op": "add", "target": t, "param": "opacity", "at": "30f", "v": 50}));
    for key in k.app.project().active().unwrap().clip(k.c).unwrap().video.keys("opacity").unwrap().iter() {
        seen.push(key.v[0])
    }
    assert_eq!(seen, [50.0; 4]);
    // vectors: a list, or components by name as in param_set
    for (at, v) in [("20f", json!([3, 4])), ("21f", json!({"x": 3}))] {
        k.ok("keyframe", json!({"op": "add", "target": t, "param": "position", "at": at, "value": v}));
    }
    let p = k.app.project();
    let keys = p.active().unwrap().clip(k.c).unwrap().video.keys("position").unwrap().clone();
    assert_eq!((keys[0].v[0], keys[0].v[1], keys[1].v[0]), (3.0, 4.0, 3.0));
}
#[test]
fn s13_a_ramp_takes_its_sound_along() {
    for (points, len) in [(json!([{"t": 0, "src": 8}, {"t": 2, "src": 12}, {"t": 3, "src": 13}]), 75), (json!([{"t": 0, "src": 8}, {"t": 5, "src": 13}]), 125)] {
        for ripple in [true, false] {
            let k = kit();
            let (pic, snd, _) = pair(&k);
            let o = k.ok("speed", json!({"op": "points", "clip": format!("clip:{pic}"), "points": points, "ripple": ripple}));
            let q = seq(&k);
            let (a, b) = (q.clip(pic).unwrap(), q.clip(snd).unwrap());
            assert_eq!((&a.remap, a.start, a.dur), (&b.remap, b.start, b.dur), "ripple {ripple}: {o}");
            assert!(!ripple || q.rate.to_frame(a.dur) == len, "{:?}", a.dur);
            assert!(o.get("warnings").is_none() || !o["warnings"].to_string().contains("keeps its speed"), "{o}");
            assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
            // one step back
            k.ok("history", json!({"op": "undo"}));
            assert!(seq(&k).clip(snd).unwrap().remap.is_empty());
        }
    }
    // a length of its own: the sound takes it too, what follows stays
    let k = kit();
    let (pic, snd, next) = pair(&k);
    let at = seq(&k).clip(next).unwrap().start;
    let r = seq(&k).rate;
    k.ok("speed", json!({"op": "points", "clip": format!("clip:{pic}"), "points": [{"t": 0, "src": 8}, {"t": 2, "src": 12}], "ripple": false, "dur": "60f"}));
    let q = seq(&k);
    let (a, b) = (q.clip(pic).unwrap(), q.clip(snd).unwrap());
    assert_eq!((r.to_frame(a.dur), a.dur, a.end()), (60, b.dur, b.end()));
    assert_eq!(q.clip(next).unwrap().start, at);
    assert_eq!(validate::validate(&k.app.project()), Vec::<String>::new());
    // not wanted: said
    let k = kit();
    let (pic, snd, _) = pair(&k);
    let o = k.ok("speed", json!({"op": "points", "clip": format!("clip:{pic}"), "points": [{"t": 0, "src": 8}, {"t": 4, "src": 10}], "ripple": false, "linked": false}));
    assert!(o["warnings"].to_string().contains(&format!("clip:{snd}")) && seq(&k).clip(snd).unwrap().remap.is_empty(), "{o}");
}
#[test]
fn s15_a_trim_says_what_stops_it() {
    let k = kit();
    let (pic, snd, next) = pair(&k);
    let trim = |op: &str, edge: &str, delta: &str, linked: bool| k.ok("trim", json!({"op": op, "clip": format!("clip:{pic}"), "edge": edge, "delta": delta, "linked": linked, "dry_run": true}));
    let o = trim("resize", "tail", "-30f", true);
    assert!(o["clamped"] == false && o["applied_f"] == -30 && o.get("stopped_by").is_none(), "{o}");
    // seconds that are no whole frame are rounded, not clamped
    let o = trim("resize", "tail", "-1.01s", true);
    assert!(o["clamped"] == false && o["applied_f"] == -25, "{o}");
    let o = trim("resize", "tail", "10f", true);
    assert!(o["clamped"] == true && o["stopped_by"].as_str().unwrap().contains(&format!("clip:{next} on V1")), "{o}");
    let o = trim("ripple", "tail", "3000f", false);
    assert!(o["clamped"] == true && o["stopped_by"].as_str().unwrap().contains("media"), "{o}");
    let o = trim("resize", "head", "-5f", false);
    assert!(o["stopped_by"].as_str().unwrap().contains("starts there"), "{o}");
    let o = trim("resize", "tail", "-500f", false);
    assert!(o["stopped_by"].as_str().unwrap().contains("one frame"), "{o}");
    let _ = snd;
}
#[test]
fn s18_events_and_the_state_of_tracks() {
    let k = kit();
    pair(&k);
    let get = |a: Value| k.ok("timeline_get", a);
    let all = get(json!({"events": "gaps"}))["gaps"].clone();
    assert!(!all.to_string().contains("\"A"), "{all}");
    let a2 = get(json!({"events": "gaps", "tracks": ["A2"]}))["gaps"].clone();
    assert_eq!((a2.as_array().unwrap().len(), &a2[0]["track"], &a2[0]["to"]["f"]), (1, &json!("A2"), &json!(25)), "{a2}");
    assert_eq!(get(json!({"events": "cuts", "tracks": ["A2"]}))["cuts"], json!([25, 75]));
    assert_eq!(get(json!({"events": "cuts", "tracks": ["V1", "A2"]}))["cuts"], json!([0, 25, 75, 100, 150]));
    // M7: name, mute, lock, sync lock, volume and ducking are in the listing
    k.ok("track", json!({"op": "set", "track": "A2", "values": {"name": "Music", "muted": true, "sync_lock": false}}));
    k.ok("param_set", json!({"target": "track:A2", "values": {"volume": -12, "duck_on": true, "duck_source": "A1"}}));
    let o = get(json!({"tracks": ["A2"]}))["tracks"][0].clone();
    assert_eq!((&o["name"], &o["muted"], &o["sync_lock"], &o["volume"], &o["duck_source"]), (&json!("Music"), &json!(true), &json!(false), &json!(-12), &json!("A1")), "{o}");
    let o = get(json!({"tracks": ["A1"]}))["tracks"][0].clone();
    assert!(["muted", "name", "volume", "sync_lock"].iter().all(|x| o.get(*x).is_none()), "{o}");
}
/// E: an error names the next call.
#[test]
fn errors_name_the_next_call() {
    let k = kit();
    let (pic, _, _) = pair(&k);
    let c = format!("clip:{pic}");
    let has = |tool: &str, a: Value, words: &[&str]| {
        let e = k.no(tool, a.clone());
        for w in words {
            assert!(e.contains(w), "{tool} {a}: '{w}' is not in: {e}")
        }
    };
    let n = format!("node:{pic}/1");
    // (of one clip it is read as that of its first node; of a selector it is said)
    has("param_set", json!({"target": "video", "values": {"exposure": 1}}), &["exposure is a grade value"]);
    has("param_set", json!({"target": "track:A1", "values": {"fade_in": 1}}), &["parameter of clips", "A1"]);
    has("param_set", json!({"target": n, "values": {"opacity": 1}}), &[&c]);
    k.ok("track", json!({"op": "set", "track": "V1", "values": {"locked": true}}));
    has("edit", json!({"op": "split", "at": "20f", "clips": [c]}), &["V1 is locked", "track(op=set, track=V1", "locked\":false"]);
    k.ok("track", json!({"op": "set", "track": "V1", "values": {"locked": false}}));
    let two = k.app.project().sequences.values().find(|s| s.name == "two").unwrap().id;
    for (tool, a) in [("edit", json!({"op": "delete", "clips": [c], "timeline": "two"})), ("param_set", json!({"target": c, "timeline": "two", "values": {"opacity": 1}}))] {
        let home = k.app.project().active_sequence;
        assert_ne!(home, two);
        has(tool, a, &[&format!("timeline:{home}"), "pass timeline"]);
    }
    k.ok("grade_node", json!({"op": "add", "clip": c}));
    has("grade_node", json!({"op": "remove", "clip": c, "node": 999}), &["no node 999", "nodes: "]);
    has("trim", json!({"op": "resize", "clip": "name:nothing", "edge": "tail", "delta": "1f"}), &["matched no clips", "first", "graded", "codec:", "disabled", "dur>"]);
    has("timeline", json!({"op": "delete", "timeline": "nope"}), &["one (timeline:", "two (timeline:"]);
    has("schema_get", json!({"kind": "params", "id": "transform"}), &["clip_video", "track_audio"]);
    has("schema_get", json!({"kind": "tool", "id": "duck"}), &["Similar"]);
    has("render", json!({"op": "start", "jobs": ["job:99999"]}), &["job:99999"]);
    has("job", json!({"op": "wait", "job": "job:99999", "timeout": 0}), &["no job:99999"]);
    has("history", json!({"op": "jump", "index": 9999}), &["index is 0 to"]);
    has("edit", json!({"op": "delete", "clips": ["nonsense"]}), &["unknown selector", "not "]);
}
/// Q-029: what one id names twice is shown twice.
#[test]
fn an_effect_that_exists_for_picture_and_sound() {
    let k = kit();
    let o = k.ok("schema_get", json!({"kind": "effect", "id": "noise_reduction"}));
    assert!(o["domains"]["video"]["params"].to_string().contains("t_luma") && o["domains"]["audio"]["params"].to_string().contains("reduction"), "{o}");
}

fn scratch(name: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("pn-agent-{name}-{}", std::process::id()));
    // numbers of processes come again
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}
#[test]
fn s14_validate_looks_at_the_range() {
    let k = kit();
    let out = scratch("s14").join("a.mov");
    let check = |a: Value| {
        let mut v = json!({"op": "validate", "path": out, "settings": {"codec": "prores422", "audio": "none"}});
        v.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        k.ok("render", v)
    };
    let all = check(json!({}));
    assert_eq!(all["frames"], 60, "{all}");
    let part = check(json!({"from": "0.4s", "to": "1s"}));
    assert_eq!((&part["frames"], &part["from"]["f"], &part["to"]["f"]), (&json!(15), &json!(10), &json!(25)), "{part}");
    assert!(part["estimated_bytes"].as_f64().unwrap() < all["estimated_bytes"].as_f64().unwrap() / 2.0, "{part}");
    // 8 s to 16 s of 59.94 begin between frames: 480 frames, and the range before it has the 480 in front of them
    k.ok("timeline", json!({"op": "create", "name": "ntsc", "rate": "59.94", "size": [64, 64]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "20s"}}));
    let (a, b) = (check(json!({"from": "0s", "to": "8s"})), check(json!({"from": "8s", "to": "16s"})));
    assert_eq!((&b["frames"], &a["to"]["f"]), (&json!(480), &b["from"]["f"]), "{a} {b}");
}
#[test]
fn s16_the_curves_of_a_media_item() {
    let k = kit();
    // 3 s of 440 Hz at -20 dBFS, mono, 16 bit
    let f = scratch("s16").join("tone.wav");
    let n = 48000 * 3u32;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + n * 2).to_le_bytes());
    b.extend(b"WAVEfmt ");
    b.extend(16u32.to_le_bytes());
    b.extend([1u8, 0, 1, 0]);
    b.extend(48000u32.to_le_bytes());
    b.extend(96000u32.to_le_bytes());
    b.extend([2u8, 0, 16, 0]);
    b.extend(b"data");
    b.extend((n * 2).to_le_bytes());
    for i in 0..n {
        b.extend((((i as f64 * 440.0 * std::f64::consts::TAU / 48000.0).sin() * 3276.7) as i16).to_le_bytes())
    }
    std::fs::write(&f, b).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let o = k.ok("audio_measure", json!({"op": "loudness", "target": m, "history": true}));
    let h = &o["history"];
    assert!((h["momentary"].as_array().unwrap().len() as i64 - 30).abs() <= 1 && h["true_peak"].as_array().unwrap().len() >= 29, "{o}");
    // one second in everything is steady: a tone at -20 dBFS peaks at -20 dBTP
    assert!((h["true_peak"][15].as_f64().unwrap() + 20.0).abs() < 0.3, "{h}");
    let part = k.ok("audio_measure", json!({"op": "loudness", "target": m, "history": true, "from": "1", "to": "2"}));
    assert_eq!((part["history"]["momentary"].as_array().unwrap().len(), part["from"]["s"].as_f64(), part["to"]["s"].as_f64()), (10, Some(1.0), Some(2.0)), "{part}");
}
/// Item 10: the key of a node, even cells, a line of scopes per clip.
#[test]
fn item_10_looking_at_things() {
    let k = kit();
    let c = format!("clip:{}", k.c);
    let n = k.ok("grade_node", json!({"op": "add", "clip": c}))["node"].as_u64().unwrap();
    k.ok("grade_node", json!({"op": "window_add", "clip": c, "node": n, "shape": "circle", "values": {"center": [0.5, 0.5], "size": [0.2, 0.2], "softness": [0, 0, 0, 0]}}));
    let key = format!("node:{}/{n}", k.c);
    let (b, _) = k.shot(json!({"op": "frame", "clip": c, "width": 64, "format": "png", "key": key}));
    let px = pixels(&b);
    let w = (px.len() as f64).sqrt() as usize;
    assert!(px[w * w / 2 + w / 2][1] > 0.95 && px[w + 1][1] < 0.05, "{:?} {:?}", px[w * w / 2 + w / 2], px[w + 1]);
    // the picture itself is grey, and a later call is not the key
    let (b, _) = k.shot(json!({"op": "frame", "clip": c, "width": 64, "format": "png"}));
    assert!((pixels(&b)[w + 1][1] - 0.5).abs() < 0.1);
    assert!(k.no("frame_get", json!({"op": "frame", "clip": c, "key": c})).contains("node:<clip>/<node>"));
    // a wide and a tall picture in cells of one size, each whole, with name and place
    let d = scratch("item10");
    let mut ids = vec![];
    for (name, w, h) in [("wide", 64u32, 16u32), ("tall", 16, 64)] {
        let f = d.join(format!("{name}.png"));
        let img = pn_media::Image { w, h, px: vec![[0.5, 0.5, 0.5, 1.0]; (w * h) as usize], color_space: "srgb".into() };
        pn_media::save_image(&f, &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
        ids.push(k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone());
    }
    let (_, o) = k.shot(json!({"op": "media", "ids": ids, "width": 400}));
    let tiles = o["tiles"].as_array().unwrap();
    assert_eq!((tiles[0]["box"][2].clone(), tiles[0]["box"][3].clone(), &tiles[0]["name"]), (tiles[1]["box"][2].clone(), tiles[1]["box"][3].clone(), &json!("wide.png")), "{o}");
    // 4:1 and 1:4 meet in a square, not in a cell as tall as the tall one
    assert_eq!(tiles[0]["box"][2], tiles[0]["box"][3], "{o}");
    assert_eq!((tiles[0]["tile"].clone(), tiles[1]["box"][0].as_i64() > tiles[0]["box"][0].as_i64()), (json!(1), true));
    // scopes: which clip, and one line each
    let o = k.ok("scope_read", json!({"clips": [c], "at": ["1s"], "format": "compact"}));
    let lines = o["frames"].as_array().unwrap();
    assert!(lines.len() == 2 && !lines[0].as_str().unwrap().contains("clip:") && lines[1].as_str().unwrap().contains(&c) && lines[1].as_str().unwrap().contains("median"), "{o}");
    let o = k.ok("scope_read", json!({"clips": [c]}));
    assert_eq!(o["frames"][0]["clip"], c, "{o}");
    // a file beside the timeline
    let f = d.join("shot.png");
    k.ok("frame_save", json!({"op": "frame", "at": ["1s"], "path": f, "overwrite": true}));
    let o = k.ok("frame_compare", json!({"a": "1s", "b": f}));
    assert!(o.to_string().contains("psnr") || o.to_string().contains("de2000"), "{o}");
    assert!(k.no("frame_compare", json!({"a": "1s", "b": format!("{}@2", f.display())})).contains("not a movie"));
}
/// R: what is written is what was meant.
#[test]
fn results_are_short() {
    let k = kit();
    let t = format!("clip:{}", k.c);
    for at in ["20f", "40f"] {
        k.ok("keyframe", json!({"op": "add", "target": t, "param": "opacity", "at": at, "value": 33.3, "ease": [0.42, 0, 0.58, 1]}));
    }
    let o = k.ok("keyframe", json!({"op": "list", "target": t, "param": "opacity"})).to_string();
    assert!(o.contains("0.42") && o.contains("33.3") && !o.contains("0.4199") && !o.contains("33.29"), "{o}");
    let s = k.ok("schema_get", json!({"kind": "tool", "id": "edit"}));
    assert!(s["input_schema"]["required"].as_array().unwrap().contains(&json!("op")), "{s}");
    let e = k.no("edit", json!({"clips": ["all"]}));
    assert!(e.contains("'op'") && e.contains("ripple_delete"), "{e}");
    let d = k.ok("param_get", json!({"target": t, "params": ["position"]})).to_string();
    assert!(d.contains("y points down"), "{d}");
}
/// `timeline op=activate name=…` did nothing and said nothing (next/story).
#[test]
fn a_timeline_is_activated_by_name_or_refused() {
    let k = kit();
    k.ok("timeline", json!({"op": "activate", "name": "two"}));
    assert_eq!(k.app.project().active().unwrap().name, "two");
    assert!(k.no("timeline", json!({"op": "activate"})).contains("needs a timeline"));
    let e = k.no("timeline", json!({"op": "activate", "name": "three"}));
    assert!(e.contains("no timeline named 'three'") && e.contains("one"), "{e}");
    k.ok("timeline", json!({"op": "rename", "timeline": "two", "name": "one"}));
    let e = k.no("timeline", json!({"op": "activate", "name": "one"}));
    assert!(e.contains("2 timelines are named 'one'"), "{e}");
}

/// core-project-settings: every key of the definition is set, inherited by new timelines, kept and read back; what cannot be has a reason.
#[test]
fn project_settings_are_complete() {
    let k = kit();
    k.ok("project_settings", json!({"op": "set", "values": {"rate": "59.94", "size": [1920, 1080], "sample_rate": 96000, "pixel_aspect": "1:1", "notes": "first day\nrain", "monitoring": {"loudness_lufs": -14, "true_peak": -2}}}));
    let g = k.ok("project_settings", json!({"op": "get"}));
    assert_eq!((&g["sample_rate"], &g["pixel_aspect"], &g["notes"]), (&json!(96000), &json!("1:1"), &json!("first day\nrain")), "{g}");
    assert_eq!((g["monitoring"]["loudness_lufs"].as_f64(), g["monitoring"]["true_peak"].as_f64()), (Some(-14.0), Some(-2.0)), "{g}");
    k.ok("timeline", json!({"op": "create", "name": "new"}));
    let q = seq(&k);
    assert_eq!((q.sample_rate, q.width, q.rate), (96000, 1920, FrameRate::new(60000, 1001)));
    // the parameters of the project object say the same
    let v = k.ok("param_get", json!({"target": "project", "params": ["sample_rate", "note"]})).to_string();
    assert!(v.contains("96000") && v.contains("rain"), "{v}");
    k.ok("param_set", json!({"target": "project", "values": {"sample_rate": "44100", "notes": ""}}));
    assert_eq!(k.ok("project_settings", json!({"op": "get"}))["sample_rate"], 44100);
    k.ok("history", json!({"op": "undo"}));
    let f = scratch("settings").join("p.pounce");
    pn_model::serialize::save_project(&k.app.project(), &f).unwrap();
    let p = pn_model::serialize::load_project(&f).unwrap();
    assert_eq!((p.default_sample_rate, p.notes.as_str()), (96000, "first day\nrain"));
    // an old file has the usual rate
    assert_eq!(pn_model::serialize::project_from_str(r#"{"format":"pounce","version":1}"#, None).map(|p| p.default_sample_rate).unwrap_or(48000), 48000);
    for (v, why) in [
        (json!({"pixel_aspect": "wide"}), "is no ratio"),
        (json!({"pixel_aspect": 9}), "out of range"),
        (json!({"timeline_pixel_aspect": "0:1"}), "above 0"),
        (json!({"sample_rate": 12345}), "48000"),
        (json!({"sample_rate": "fast"}), "Hz"),
        (json!({"notes": 5}), "text"),
        (json!({"monitoring": {"brightness": 1}}), "loudness_lufs"),
        (json!({"monitoring": 3}), "loudness_lufs"),
        (json!({"colour": 1}), "monitoring"),
    ] {
        let before = k.app.project();
        let e = k.no("project_settings", json!({"op": "set", "values": v}));
        assert!(e.contains(why), "{v}: {e}");
        assert!(*before == *k.app.project(), "{v} left something behind");
    }
}
/// Q-045: an answer "refused" means that nothing happened. `new` and `close` with a file that cannot be written keep the open project, its
/// history and its name.
#[test]
fn a_refused_new_or_close_keeps_the_open_project() {
    let dir = std::env::temp_dir().join(format!("pounce-refused-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("file"), "x").unwrap();
    let home = std::path::PathBuf::from(std::env::var("POUNCE_HOME").expect("cargo sets it"));
    for op in ["new", "close"] {
        // a folder that is a file; the folder that the product keeps for itself
        for path in [dir.join("file/a.pounce"), home.join("a.pounce")] {
            let app = pn_commands::App::new(pn_engine::Engine::new());
            let c = pn_commands::Ctx::none();
            app.call(&c, "project", serde_json::json!({"op": "new", "name": "mine", "discard": true})).unwrap();
            app.call(&c, "timeline", serde_json::json!({"op": "create", "name": "t", "rate": "25", "size": [320, 180]})).unwrap();
            app.call(&c, "place", serde_json::json!({"source": {"kind": "generator", "generator": "solid", "duration": "2s"}})).unwrap();
            let doc = &app.engine.doc;
            let (was, rev, steps) = (doc.snapshot(), doc.revision(), doc.history().len());
            let e = app.call(&c, "project", serde_json::json!({"op": op, "name": "other", "path": path, "discard": true})).map(|o| o.json);
            assert!(e.is_err(), "{op} {}: {e:?}", path.display());
            let now = doc.snapshot();
            assert_eq!((now.name.as_str(), now.uuid.as_str(), now.sequences.len()), (was.name.as_str(), was.uuid.as_str(), was.sequences.len()), "{op} {}", path.display());
            assert_eq!((doc.revision(), doc.history().len()), (rev, steps), "{op} {}", path.display());
        }
    }
    std::fs::remove_dir_all(&dir).unwrap();
}
