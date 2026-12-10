//! `mcp-state`: the reads together are the whole state. What project_get, timeline_get, param_get and fx say of a film is put together again, with
//! nothing else, and is the same film, to the bit, as it would be written into a file. And the reads keep their word: sections, pages, times in every
//! form, the revision. (Media are files; they are there in both.)
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
}
/// Every kind of object, with values that are not the usual ones.
fn film() -> Kit {
    let r = FrameRate::new(25, 1);
    let dur = Time::SECOND * 60;
    let mut p = Project { name: "film".into(), ..Default::default() };
    for n in ["a", "b"] {
        let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
        let audio = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
        let info = MediaInfo { duration: dur, video: vec![video], audio: vec![audio], ..Default::default() };
        p.add_media(MediaItem { name: n.into(), path: format!("/{n}"), offline: true, info, color_space_override: "nlog".into(), ..Default::default() });
    }
    let media: Vec<Id> = p.media.keys().copied().collect();
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let k = Kit { app };
    k.ok("timeline", json!({"op": "create", "name": "one", "rate": "25", "size": [1280, 720], "video_tracks": 3, "audio_tracks": 2}));
    let mut v = vec![];
    for (i, m) in [0, 1, 0, 1].iter().enumerate() {
        let o = k.ok("place", json!({"source": {"media": format!("media:{}", media[*m]), "in": 2 + i, "out": 6 + i}, "mode": "overwrite", "at": i as f64 * 5.0}));
        v.push((o["video"][0].as_str().unwrap().to_string(), o["audio"][0].as_str().unwrap().to_string()));
    }
    // two that touch, for a transition
    let t = k.ok("place", json!({"source": {"media": format!("media:{}", media[0]), "in": 20, "out": 23}, "mode": "overwrite", "at": 4}))["video"][0].as_str().unwrap().to_string();
    k.ok("transition", json!({"op": "set", "clips": [t], "edge": "head", "type": "cross_dissolve", "dur": "10f"}));
    let (a, s) = (&v[0].0, &v[0].1);
    k.ok("param_set", json!({"target": a, "values": {"position": [12.5, -40], "opacity": 62, "zoom": 1.25, "blend": "screen", "name": "opening", "label": "orange", "fade_in": "12f", "rotation": {"keys": [{"t": 0, "v": 0, "interp": "bezier", "ease": [0.2, 0.1, 0.7, 1]}, {"t": 1.2, "v": 33}]}}}));
    k.ok("param_set", json!({"target": s, "values": {"volume": -7.5, "pan": 0.25, "fade_out": 0.4}}));
    k.ok("param_set", json!({"target": &v[1].0, "values": {"enabled": false, "note": "later"}}));
    k.ok("speed", json!({"op": "set", "clips": [v[3].0], "speed": 2}));
    k.ok("fx", json!({"op": "add", "target": a, "type": "gaussian_blur", "values": {"radius": 12}}));
    k.ok("fx", json!({"op": "add", "target": "track:A1", "type": "compressor"}));
    k.ok("fx", json!({"op": "add", "target": "master", "type": "limiter"}));
    k.ok("param_set", json!({"target": format!("node:{}/1", &a[5..]), "values": {"exposure": 0.7, "saturation": 10, "gain": [1.05, 1, 0.95, 1]}}));
    k.ok("grade", json!({"op": "set_curve", "clip": a, "curve": "y", "points": [[0, 0], [0.4, 0.5], [1, 1]]}));
    k.ok("grade_node", json!({"op": "window_add", "clip": a, "shape": "circle"}));
    k.ok("grade", json!({"op": "pipeline", "clips": [v[2].0], "mode": "bypass"}));
    k.ok("title", json!({"op": "add", "text": "Title\nof two lines", "at": 21, "dur": 3, "values": {"size": 0.2}}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[0].id, "duration": 2}, "mode": "overwrite", "at": 30, "track": "V2"}));
    k.ok("subtitle", json!({"op": "add_many", "items": [{"text": "one", "start": 0.0, "end": 1.5}, {"text": "two", "start": 2.0, "end": 3.0}]}));
    k.ok("marker", json!({"op": "add", "at": 3, "name": "here", "note": "look", "color": "orange", "dur": 2}));
    k.ok("marker", json!({"op": "add", "at": 9.2, "name": "there", "enabled": false}));
    k.ok("timeline", json!({"op": "set_range", "in": 1, "out": 12}));
    k.ok("track", json!({"op": "set", "track": "V2", "values": {"name": "titles", "locked": true, "label": "green"}}));
    k.ok("param_set", json!({"target": "track:A1", "values": {"volume": -3, "pan": -0.5, "eq_on": true}}));
    k.ok("track", json!({"op": "set", "track": "A2", "values": {"muted": true}}));
    k.ok("param_set", json!({"target": "track:A2", "values": {"duck_on": true}}));
    k.ok("param_set", json!({"target": "master", "values": {"volume": -1.5}}));
    k.ok("color_manage", json!({"op": "set", "values": {"drt": "filmic", "paper_white": 120}}));
    k.ok("color_manage", json!({"op": "rule_set", "match": "nlog", "mode": "managed"}));
    k.ok("timeline", json!({"op": "create", "name": "two", "rate": "30000/1001", "size": [640, 360]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": schemas::GENERATORS[1].id, "duration": 4}}));
    k
}
fn id(v: &Value) -> Id {
    v.as_u64().or_else(|| v.as_str()?.rsplit(':').next()?.parse().ok()).unwrap_or_else(|| panic!("{v} is no id"))
}
/// Values as they are read, as the set that is stored.
fn values(s: &'static ParamSchema, v: &Value) -> ParamSet {
    let mut out = ParamSet::default();
    for (k, x) in v.as_object().into_iter().flatten() {
        if let Err(e) = pn_commands::value::set(&mut out, s, k, x, None, None) {
            panic!("{}.{k} = {x} cannot be put back: {e:#}", s.id)
        }
    }
    out
}
/// Everything that can be read of a film.
fn dump(k: &Kit) -> Value {
    let p = k.ok("project_get", json!({}));
    let mut timelines = vec![];
    for t in p["timelines"].as_array().unwrap() {
        let tl = &t["id"];
        let mut o = json!({"get": k.ok("timeline_get", json!({"timeline": tl, "format": "full", "limit": 5000})), "own": k.ok("param_get", json!({"target": tl, "timeline": tl, "all": true})), "master": k.ok("param_get", json!({"target": "master", "timeline": tl}))});
        o["master_fx"] = k.ok("fx", json!({"op": "list", "target": "master", "timeline": tl}));
        let labels: Vec<String> = o["get"]["tracks"].as_array().unwrap().iter().map(|t| t["track"].as_str().unwrap().to_string()).collect();
        for l in labels {
            let a = format!("track:{l}");
            o["tracks"][&l] = json!({"all": k.ok("param_get", json!({"target": a, "timeline": tl, "all": true})), "set": k.ok("param_get", json!({"target": a, "timeline": tl})), "fx": if l.starts_with('A') { k.ok("fx", json!({"op": "list", "target": a, "timeline": tl})) } else { Value::Null }});
        }
        let marks: Vec<Value> = o["get"]["markers"].as_array().cloned().unwrap_or_default();
        for m in marks {
            let a = format!("marker:{}", m["id"]);
            o["markers"][m["id"].to_string()] = k.ok("param_get", json!({"target": a, "timeline": tl, "all": true}));
        }
        timelines.push(o)
    }
    json!({"project": p, "timelines": timelines})
}
/// A parameter in a description of an object.
fn own(v: &Value, name: &str) -> Value {
    let of = |v: &Value| v["params"].as_array().and_then(|l| l.iter().find(|x| x["id"] == name).map(|x| x["value"].clone()));
    of(&v["own"]).or_else(|| of(v)).or_else(|| v["sets"].as_array()?.iter().find_map(of)).unwrap_or(Value::Null)
}
/// The timeline that a dump describes.
fn rebuild(o: &Value) -> Sequence {
    let g = &o["get"];
    let rate = |v: &Value| serde_json::from_value(v.clone()).unwrap();
    let mut s = Sequence { id: id(&g["timeline"]), name: g["name"].as_str().unwrap().into(), rate: rate(&g["rate"]), width: g["size"][0].as_u64().unwrap() as u32, height: g["size"][1].as_u64().unwrap() as u32, ..Default::default() };
    s.sample_rate = own(&o["own"], "sample_rate").as_str().and_then(|x| x.parse().ok()).or_else(|| own(&o["own"], "sample_rate").as_u64().map(|x| x as u32)).unwrap_or(s.sample_rate);
    s.drop_frame = own(&o["own"], "drop_frame") == true;
    s.by_ai = g.get("by_ai").map_or(Default::default(), |b| serde_json::from_value(b.clone()).unwrap());
    for t in g["tracks"].as_array().unwrap() {
        let label = t["track"].as_str().unwrap();
        let more = &o["tracks"][label];
        let mut x = Track { id: id(&t["id"]), kind: match &label[..1] { "V" => TrackKind::Video, "A" => TrackKind::Audio, _ => TrackKind::Subtitle }, ..Default::default() };
        x.name = own(&more["all"], "name").as_str().unwrap_or_default().to_string();
        for (n, f) in [("locked", &mut x.locked), ("muted", &mut x.muted), ("solo", &mut x.solo), ("sync_lock", &mut x.sync_lock), ("target", &mut x.target)] {
            if let Some(b) = t[n].as_bool() {
                *f = b
            }
        }
        if let Some(l) = t.get("label") {
            x.label = serde_json::from_value(l.clone()).unwrap()
        }
        if let Some(b) = t.get("by_ai") {
            x.by_ai = serde_json::from_value(b.clone()).unwrap()
        }
        if x.kind == TrackKind::Audio {
            x.audio = values(schemas::track_audio(), &more["set"]["values"]);
            x.afx = effects(&more["fx"])
        }
        for c in t["clips"].as_array().unwrap() {
            let mut v = c.clone();
            v["id"] = json!(id(&c["id"]));
            let m = v.as_object_mut().unwrap();
            for k in ["f", "start_tc", "video", "audio"] {
                m.shift_remove(k);
            }
            let mut clip: Clip = serde_json::from_value(v).unwrap_or_else(|e| panic!("{c}: {e}"));
            clip.video = values(schemas::clip_video(), &c["video"]);
            clip.audio = values(schemas::clip_audio(), &c["audio"]);
            x.clips.push(Arc::new(clip))
        }
        match x.kind {
            TrackKind::Video => s.video.insert(0, Arc::new(x)),
            TrackKind::Audio => s.audio.push(Arc::new(x)),
            _ => s.subs.push(Arc::new(x)),
        }
    }
    for m in g["markers"].as_array().into_iter().flatten() {
        let all = &o["markers"][m["id"].to_string()];
        let time = |v: &Value| Time::from_secs(v.as_f64().unwrap_or(0.0));
        let mut x = Marker { id: id(&m["id"]), t: time(&m["s"]), name: m["name"].as_str().unwrap_or("").into(), note: m["note"].as_str().unwrap_or("").into(), ..Default::default() };
        x.dur = time(&own(all, "duration"));
        x.off = own(all, "enabled") == false;
        let l = own(all, "label");
        if l.is_string() {
            x.color = serde_json::from_value(l).unwrap()
        }
        s.markers.push(x)
    }
    let at = |v: &Value| (!v.is_null()).then(|| Time::from_secs(v["s"].as_f64().unwrap()));
    (s.mark_in, s.mark_out) = (at(&g["in"]), at(&g["out"]));
    s.master = values(schemas::track_audio(), &o["master"]["values"]);
    s.master_fx = effects(&o["master_fx"]);
    s
}
fn effects(v: &Value) -> Vec<Effect> {
    let l = &v["effects"][0];
    l["audio"].as_array().or(l["master"].as_array()).into_iter().flatten().map(|f| {
        let t = f["type"].as_str().unwrap();
        let s = schemas::audio_fx(t).unwrap_or_else(|| panic!("{f}"));
        Effect { id: id(&f["fx"]), kind: t.into(), enabled: f["enabled"] != false, params: values(s, &f["values"]), ..Effect::new(0, t) }
    }).collect()
}
/// Where two values differ.
fn differ(at: &str, a: &Value, b: &Value, out: &mut Vec<String>) {
    match (a, b) {
        (Value::Object(x), Value::Object(y)) => {
            for k in x.keys().chain(y.keys().filter(|k| !x.contains_key(*k))) {
                differ(&format!("{at}.{k}"), &a[k], &b[k], out)
            }
        }
        (Value::Array(x), Value::Array(y)) if x.len() == y.len() => x.iter().zip(y).enumerate().for_each(|(i, (x, y))| differ(&format!("{at}[{i}]"), x, y, out)),
        _ if a != b => out.push(format!("{at}: {a} was read as {b}")),
        _ => {}
    }
}
#[test]
fn what_is_read_is_the_whole_film() {
    let k = film();
    let d = dump(&k);
    let p = k.app.project();
    let mut bad = vec![];
    let mut q = (*p).clone();
    for o in d["timelines"].as_array().unwrap() {
        let mut s = rebuild(o);
        differ(&s.name.clone(), &serde_json::to_value(&*p.sequences[&s.id]).unwrap(), &serde_json::to_value(&s).unwrap(), &mut bad);
        // (what moved its things is of the file alone, for joins)
        s.went = p.sequences[&s.id].went.clone();
        q.sequences.insert(s.id, Arc::new(s));
    }
    q.color = serde_json::from_value(d["project"]["color"].clone()).unwrap();
    q.camera_rules = serde_json::from_value(d["project"]["camera_rules"].clone()).unwrap();
    q.name = d["project"]["project"]["name"].as_str().unwrap().into();
    q.by_ai = d["project"]["project"].get("by_ai").map_or(Default::default(), |b| serde_json::from_value(b.clone()).unwrap());
    q.default_rate = serde_json::from_value(d["project"]["project"]["default_rate"].clone()).unwrap();
    assert!(bad.is_empty(), "{} differences: {bad:#?}", bad.len());
    // the file would be the same
    let file = |p: &Project| pn_model::serialize::project_bytes(p, None).unwrap();
    assert_eq!(hash64(file(&p).as_bytes(), 0), hash64(file(&q).as_bytes(), 0));
    // and what differs would be seen: one value of one clip
    let mut other = q.clone();
    let sid = other.active_sequence;
    other.sequences.values_mut().for_each(|s| {
        if s.id != sid {
            Arc::make_mut(&mut Arc::make_mut(&mut Arc::make_mut(s).video[0]).clips[0]).note = "x".into()
        }
    });
    assert_ne!(file(&p), file(&other));
}
#[test]
fn sections_pages_times_and_the_revision() {
    let k = film();
    // a section is what was asked for, and the same as in the whole
    let whole = k.ok("project_get", json!({}));
    for f in ["project", "color", "timelines", "media", "cameras"] {
        let o = k.ok("project_get", json!({"fields": [f]}));
        assert_eq!(o[f], whole[f], "{f}");
        for other in ["project", "color", "timelines", "media", "cameras"].iter().filter(|x| **x != f) {
            assert!(o[*other].is_null(), "{f} brings {other}")
        }
    }
    // pages
    let ids = |v: &Value| -> Vec<String> { v["media"].as_array().or(v["items"].as_array()).unwrap_or_else(|| panic!("{v}")).iter().map(|m| m["id"].to_string()).collect() };
    let all = ids(&k.ok("media_get", json!({})));
    let paged: Vec<String> = (0..all.len()).flat_map(|i| ids(&k.ok("media_get", json!({"limit": 1, "offset": i})))).collect();
    assert_eq!((all.len(), &paged), (2, &all));
    let tl = whole["timelines"].as_array().unwrap().iter().find(|t| t["name"] == "one").unwrap()["id"].clone();
    let get = |a: Value| {
        let mut v = json!({"timeline": tl});
        v.as_object_mut().unwrap().extend(a.as_object().unwrap().clone());
        k.ok("timeline_get", v)
    };
    let clips = |v: &Value| -> Vec<String> { v["tracks"].as_array().unwrap().iter().flat_map(|t| t["clips"].as_array().unwrap()).map(|c| c.as_str().map_or_else(|| c["id"].as_str().unwrap().to_string(), |l| l.split_whitespace().find(|w| w.starts_with("clip:")).unwrap().to_string())).collect() };
    let full = get(json!({"format": "full"}));
    assert_eq!(clips(&full), clips(&get(json!({}))), "compact and full are the same clips");
    let few = get(json!({"limit": 3}));
    assert!(clips(&few).len() == 3 && few["truncated"].as_str().is_some_and(|t| t.starts_with("3 of")), "{}", few["truncated"]);
    // a track by its label; a range: in seconds, frames, timecode, words
    for t in ["V1", "V2", "A1", "S1"] {
        let o = get(json!({"tracks": [t]}));
        assert!(o["tracks"].as_array().unwrap().len() == 1 && o["tracks"][0]["track"] == t, "{o}");
    }
    let want = clips(&get(json!({"from": 5, "to": 10})));
    assert!(!want.is_empty() && want.len() < clips(&full).len());
    for (from, to) in [(json!("5s"), json!("10s")), (json!("125f"), json!("250f")), (json!("00:00:05:00"), json!("00:00:10:00")), (json!(5.0), json!("250f"))] {
        assert_eq!(clips(&get(json!({"from": from, "to": to}))), want, "{from} to {to}");
    }
    // a time is told in all forms, and they are one
    let i = &full["in"];
    assert_eq!((&i["s"], &i["f"], &i["tc"]), (&json!(1.0), &json!(25), &json!("00:00:01:00")), "{i}");
    let c = &full["tracks"].as_array().unwrap().iter().find(|t| t["track"] == "V1").unwrap()["clips"][0];
    assert_eq!((c["f"][0].as_i64(), c["start_tc"].as_str()), (Some(0), Some("00:00:00:00")), "{c}");
    // the revision: the same in every read, another one after an edit, and an edit that expects the old one is refused
    let rev = |tool: &str, a: Value| k.ok(tool, a)["rev"].as_u64().unwrap_or_else(|| panic!("{tool} tells no revision"));
    let (a, b) = (rev("project_get", json!({})), rev("timeline_get", json!({})));
    assert_eq!((a, b), (k.app.engine.doc.revision(), a));
    k.ok("marker", json!({"op": "add", "at": 1, "timeline": tl}));
    let now = rev("project_get", json!({}));
    assert!(now > a);
    let e = format!("{:#}", k.run("marker", json!({"op": "add", "at": 2, "timeline": tl, "expect_rev": a})).unwrap_err());
    assert!(e.contains(&a.to_string()) || e.contains(&now.to_string()), "{e}");
    let seen: BTreeSet<u64> = [rev("project_get", json!({})), rev("timeline_get", json!({"timeline": tl}))].into();
    assert_eq!(seen, [now].into());
}
/// A lock is against changes: grades of a locked track are read as before, the keys in them and where a value is from too.
#[test]
fn a_locked_track_is_read() {
    let k = film();
    let p = k.app.project();
    let s = p.sequences.values().find(|s| s.name == "one").unwrap();
    let t = s.video.iter().find(|t| t.clips.iter().any(|c| c.grade.as_ref().is_some_and(|g| g.nodes.iter().any(|n| !n.windows.is_empty())))).unwrap();
    let (c, g) = t.clips.iter().find_map(|c| c.grade.as_ref().map(|g| (c.id, g.clone()))).unwrap();
    let n = g.nodes.iter().find(|n| !n.windows.is_empty()).unwrap();
    let tl = format!("timeline:{}", s.id);
    let read = || -> Vec<Value> {
        [format!("node:{c}/{}", n.id), format!("window:{}", n.windows[0].id)]
            .iter()
            .flat_map(|a| [k.ok("param_get", json!({"target": a, "timeline": tl, "all": true})), k.ok("param_get", json!({"target": a, "timeline": tl})), k.ok("keyframe", json!({"op": "list", "target": a, "timeline": tl, "param": if a.starts_with("node") { "exposure" } else { "center" }}))])
            .collect()
    };
    let before = read();
    k.ok("track", json!({"op": "set", "timeline": tl, "track": format!("track:{}", t.id), "values": {"locked": true}}));
    let mut after = read();
    // (the revision is another one)
    for (a, b) in after.iter_mut().zip(&before) {
        if let Some(r) = b.get("rev") {
            a["rev"] = r.clone()
        }
    }
    assert_eq!(after, before);
    // and it is locked
    assert!(format!("{:#}", k.run("param_set", json!({"target": format!("node:{c}/{}", n.id), "timeline": tl, "values": {"exposure": 1}})).unwrap_err()).contains("locked"));
}
/// (`mcp-state`: media, bins and the other settings.) What media_get, param_get and project_get say of the pool and the settings is put together again, from
/// nothing but what a file itself holds (`info`), and is the same: a read that lost one of them would be seen.
#[test]
fn what_is_read_of_the_pool_is_the_whole_pool() {
    let k = pool();
    let p = k.app.project();
    let mut q = Project { uuid: p.uuid.clone(), next_id: p.next_id, active_sequence: p.active_sequence, sequences: p.sequences.clone(), camera_rules: p.camera_rules.clone(), ..Project::default() };
    let (got, set, own) = (k.ok("project_get", json!({})), k.ok("project_settings", json!({"op": "get"})), k.ok("param_get", json!({"target": "project", "all": true})));
    // settings
    q.name = got["project"]["name"].as_str().unwrap().into();
    q.default_rate = serde_json::from_value(got["project"]["default_rate"].clone()).unwrap();
    q.by_ai = got["project"].get("by_ai").map_or(Default::default(), |b| serde_json::from_value(b.clone()).unwrap());
    (q.default_w, q.default_h) = (set["size"][0].as_u64().unwrap() as u32, set["size"][1].as_u64().unwrap() as u32);
    q.default_sample_rate = set["sample_rate"].as_u64().unwrap() as u32;
    q.notes = set["notes"].as_str().unwrap().into();
    q.lut_dirs = set["lut_dirs"].as_array().unwrap().iter().map(|x| x.as_str().unwrap().to_string()).collect();
    q.color = serde_json::from_value(got["color"].clone()).unwrap();
    q.vars = {
        let o = k.ok("variables", json!({"op": "list"}));
        o["own"].as_object().unwrap_or_else(|| panic!("{o}")).clone()
    }.iter().map(|(a, b)| (a.clone(), b.as_str().unwrap().to_string())).collect();
    assert_eq!(own["params"].as_array().unwrap().iter().find(|x| x["id"] == "note").unwrap()["value"], json!(q.notes));
    // bins
    q.bins = serde_json::from_value(got["bins"].clone()).unwrap();
    // media
    let ids: Vec<Id> = k.ok("media_get", json!({"limit": 1000}))["items"].as_array().unwrap().iter().map(|m| id(&m["id"])).collect();
    assert_eq!(ids, p.media.keys().copied().collect::<Vec<_>>());
    for i in ids {
        let g = k.ok("media_get", json!({"ids": [format!("media:{i}")], "fields": ["basic", "streams", "meta", "color"]}))["items"][0].clone();
        let all = k.ok("param_get", json!({"target": format!("media:{i}"), "all": true}));
        let v = |n: &str| own_of(&all, n);
        let text = |n: &str| v(n).as_str().unwrap_or_else(|| panic!("{n}: {all}")).to_string();
        let float = |n: &str| v(n).as_f64().unwrap_or_else(|| panic!("{n}: {all}")) as f32;
        let mark = |n: &str| g["marks_s"][n].as_f64().map(Time::from_secs);
        let mut m = MediaItem { id: i, name: text("name"), path: text("path"), info: p.media[&i].info.clone(), offline: true, ..Default::default() };
        m.bin = g.get("bin").map_or(0, id);
        m.label = serde_json::from_value(v("label")).unwrap();
        m.flags = g.get("flags").map_or(vec![], |x| serde_json::from_value(x.clone()).unwrap());
        m.rating = v("rating").as_f64().unwrap_or_else(|| panic!("{}", v("rating"))) as i8;
        m.notes = text("note");
        m.keywords = g["keywords"].as_array().into_iter().flatten().map(|x| x.as_str().unwrap().to_string()).collect();
        assert_eq!(text("keywords"), m.keywords.join(", "));
        (m.mark_in, m.mark_out, m.sound_in, m.sound_out) = (mark("in"), mark("out"), mark("sound_in"), mark("sound_out"));
        m.color_space_override = text("color_space");
        m.range_override = match text("range").as_str() { "video" => Some(false), "full" => Some(true), _ => None };
        m.exposure = float("exposure");
        m.pipeline = ColorPipeline { mode: serde_json::from_value(v("mode")).unwrap(), lut: text("lut"), lut_input: text("lut_input"), lut_output: text("lut_output"), lut_mix: float("lut_mix"), look: text("look"), look_mix: float("look_mix"), hdr: None, late_blue: false };
        let modes = ["stereo", "left", "right", "mono"];
        m.channel_mode = modes.iter().position(|x| *x == text("channel_mode")).unwrap_or_else(|| panic!("{}", text("channel_mode"))) as u8;
        m.channel_order = text("channel_order").split(' ').filter(|x| !x.is_empty()).map(|x| x.parse().unwrap()).collect();
        m.proxy_path = text("proxy");
        m.decode.turn = v("rotation").as_str().map_or_else(|| v("rotation").as_f64().unwrap_or_else(|| panic!("{}", v("rotation"))) as u16, |x| x.parse().unwrap());
        m.decode.par = (float("pixel_aspect") * 10000.0).round() as u32;
        let rate = m.info.video.first().map_or(FrameRate::new(25, 1), |x| x.rate);
        m.decode.start_tc = Some(text("start_timecode")).filter(|t| !t.is_empty()).and_then(|t| rate.parse_timecode(&t)).map(|t| t.0);
        m.fields = g.get("fields").map_or(Default::default(), |x| serde_json::from_value(x.clone()).unwrap());
        m.good = g["good"] == true;
        m.limit = g["subclip_s"].as_array().map(|l| [Time::from_secs(l[0].as_f64().unwrap()), Time::from_secs(l[1].as_f64().unwrap())]);
        m.order = g["order"].as_f64().unwrap_or(0.0);
        m.by_ai = g.get("by_ai").map_or(Default::default(), |b| serde_json::from_value(b.clone()).unwrap());
        q.media.insert(i, Arc::new(m));
    }
    let mut bad = vec![];
    // (chosen: the first footage does not decide the settings; no read is needed to make the same film of it)
    q.default_chosen = p.default_chosen;
    // (which opening gave a number is told to nobody)
    q.origins = p.origins.clone();
    differ("", &serde_json::to_value(&*p).unwrap(), &serde_json::to_value(&q).unwrap(), &mut bad);
    assert!(bad.is_empty(), "{} differences: {bad:#?}", bad.len());
    let file = |p: &Project| pn_model::serialize::project_bytes(p, None).unwrap();
    assert_eq!(hash64(file(&p).as_bytes(), 0), hash64(file(&q).as_bytes(), 0));
    // what people decide about media is all there
    for (n, what) in [("marks", p.media[&1].mark_in.is_some()), ("flags", !p.media[&1].flags.is_empty()), ("order", p.media.values().any(|m| m.order != 0.0)), ("limit", p.media.values().any(|m| m.limit.is_some())), ("good", p.media.values().any(|m| m.good)), ("bin off", p.bins.iter().any(|b| b.off))] {
        assert!(what, "{n} is not in the pool of this test")
    }
}
fn own_of(v: &Value, name: &str) -> Value {
    v["params"].as_array().and_then(|l| l.iter().find(|x| x["id"] == name).map(|x| x["value"].clone())).unwrap_or(Value::Null)
}
/// Media with something of everything that people decide about them, bins, and settings that are not the usual ones.
fn pool() -> Kit {
    let k = film();
    let p = k.app.project();
    let m: Vec<String> = p.media.keys().map(|i| format!("media:{i}")).collect();
    let day = k.ok("media_set", json!({"op": "bin_create", "name": "Day 1"}))["bin"].clone();
    let inner = k.ok("media_set", json!({"op": "bin_create", "name": "Close", "parent": day}))["bin"].clone();
    k.ok("media_set", json!({"op": "bin_set", "bin": inner, "color": "teal"}));
    k.ok("media_set", json!({"op": "bin_create", "name": "Rated", "query": "rating:4"}));
    k.ok("media_set", json!({"op": "bin_move", "ids": [m[0]], "bin": inner}));
    k.ok("media_set", json!({"op": "set", "ids": [m[0]], "values": {"name": "Opening", "label": "orange", "rating": 4, "notes": "take it", "keywords": ["sea", "rain"], "exposure": 0.5}}));
    k.ok("media_set", json!({"op": "mark", "ids": [m[0]], "in": 3, "out": 9}));
    k.ok("param_set", json!({"target": m[0], "values": {"scene": "12", "take": "3", "camera": "B", "reel": "A001", "range": "full", "lut": "builtin:clean_cinema", "mode": "lut", "lut_input": "auto", "lut_mix": 0.5, "channel_mode": "mono", "channel_order": "2 1", "rotation": 90, "start_timecode": "10:00:00:00"}}));
    k.ok("flag", json!({"op": "set", "ids": [m[0]], "colors": ["pink", "blue"]}));
    k.ok("media_subclip", json!({"op": "create", "id": m[1], "in": 5, "out": 9, "name": "part"}));
    k.ok("keywords", json!({"op": "apply", "ids": [m[1]], "names": ["wide"]}));
    k.ok("media_table", json!({"op": "set", "cells": [{"id": m[1], "column": "field:director", "value": "she"}]}));
    let part = k.app.project().media.keys().max().copied().unwrap();
    k.ok("media_set", json!({"op": "order", "ids": [format!("media:{part}")], "before": m[1]}));
    k.ok("media_set", json!({"op": "mark", "ids": [m[1]], "in": 2, "out": 12, "sound_in": 1}));
    k.ok("media_table", json!({"op": "set", "cells": [{"id": m[1], "column": "good", "value": true}]}));
    k.ok("media_set", json!({"op": "bin_set", "bin": day, "enabled": false}));
    k.ok("variables", json!({"op": "set", "name": "client", "value": "Sea"}));
    k.ok("project_settings", json!({"op": "set", "values": {"notes": "of the film", "rate": "24", "size": [2048, 858], "sample_rate": 96000}}));
    k
}
