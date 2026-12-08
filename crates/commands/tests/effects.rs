//! W4 of gate V-6, run 5: what an edit of a parameter is accepted for has an effect there, in the picture or in the sound; what can have none is refused.
//! Every parameter of a clip with every kind of clip, measured: set by a person (nothing is refused), shown and heard before and after.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::{ParamSchema, ParamType, schemas};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

fn call(app: &App, actor: &'static str, tool: &str, a: Value) -> Result<(Value, Vec<u64>)> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor, ..Ctx::none() }, tool, a)).map(|o| (o.json, o.images.iter().map(|i| hash64(&i.bytes, 0)).collect()))
}
fn ok(app: &App, tool: &str, a: Value) -> Value {
    call(app, "person", tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).0
}
fn put(d: &Path, n: &str, s: &[u8]) -> PathBuf {
    std::fs::create_dir_all(d).unwrap();
    std::fs::write(d.join(n), s).unwrap();
    d.join(n)
}
fn wav(d: &Path) -> PathBuf {
    let pcm: Vec<u8> = (0..48000 * 6).flat_map(|i| { let t = i as f32 / 48000.0; let x = ((t * 440.0 * 6.283).sin() * 9000.0) as i16; let y = ((t * 660.0 * 6.283).sin() * 5000.0) as i16; [x, y] }).flat_map(i16::to_le_bytes).collect();
    let mut b = b"RIFF".to_vec();
    b.extend((36 + pcm.len() as u32).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x02\0");
    b.extend(48000u32.to_le_bytes());
    b.extend((48000u32 * 4).to_le_bytes());
    b.extend(b"\x04\0\x10\0data");
    b.extend((pcm.len() as u32).to_le_bytes());
    b.extend(pcm);
    put(d, "tone.wav", &b)
}
fn png(d: &Path) -> PathBuf {
    let mut i = pn_media::Image { w: 96, h: 40, px: vec![[0.2, 0.4, 0.6, 1.0]; 96 * 40], color_space: "srgb".into() };
    (0..40).for_each(|y| (0..96).for_each(|x| if (x / 7 + y / 5) % 2 == 0 { i.px[y * 96 + x] = [0.8, 0.3, 0.1, 1.0] }));
    put(d, "still.png", &pn_media::encode_image(&i, pn_media::ImageFormat::Png8, 1.0).unwrap())
}
struct Stage {
    app: Arc<App>,
    dir: PathBuf,
    /// (kind, clip)
    clips: Vec<(&'static str, String)>,
    _home: Home,
}
impl Drop for Stage {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn stage(n: &str) -> Stage {
    let _home = Home::new();
    let dir = std::env::temp_dir().join(format!("pn-effects-{n}-{}", std::process::id()));
    let (tone, still) = (wav(&dir), png(&dir));
    let app = App::new(Engine::new());
    ok(&app, "project", json!({"op": "new", "name": "e", "rate": "25", "discard": true}));
    let m = ok(&app, "media_import", json!({"paths": [tone, still]}));
    let of = |x: &str| m["imported"].as_array().unwrap().iter().find(|i| i["name"].as_str().unwrap().contains(x)).unwrap()["id"].as_str().unwrap().to_string();
    // what is nested: moving pictures and a tone
    let inner = ok(&app, "timeline", json!({"op": "create", "name": "inner", "rate": "25", "size": [96, 72]}))["timeline"].clone();
    ok(&app, "place", json!({"source": {"kind": "generator", "generator": "noise", "duration": 6}, "mode": "overwrite", "at": 0}));
    ok(&app, "place", json!({"source": {"media": of("tone")}, "mode": "overwrite", "at": 0}));
    ok(&app, "timeline", json!({"op": "create", "name": "main", "rate": "25", "size": [128, 72], "video_tracks": 1, "audio_tracks": 1}));
    let mut clips = vec![];
    let mut at = 0.0;
    let one = |o: Value, k: &str| o[k][0].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    for (kind, src) in [
        ("still", json!({"media": of("still"), "duration": 2})),
        ("generator", json!({"kind": "generator", "generator": "checkerboard", "duration": 2})),
        ("title", json!({"kind": "title", "text": "Title", "duration": 2})),
        ("compound", json!({"kind": "compound", "timeline": inner, "in": 0, "out": 2, "audio": false})),
    ] {
        clips.push((kind, one(ok(&app, "place", json!({"source": src, "mode": "overwrite", "at": at, "track": "V1"})), "video")));
        at += 2.0;
    }
    // a composition: no media of its own
    let alone = one(ok(&app, "place", json!({"source": {"media": of("still"), "duration": 2}, "mode": "overwrite", "at": at, "track": "V1"})), "video");
    clips.push(("composition", ok(&app, "comp", json!({"op": "create", "clips": [alone]}))["clip"].as_str().unwrap().to_string()));
    // an adjustment over a picture, with an effect and a grade
    ok(&app, "place", json!({"source": {"media": of("still"), "duration": 2}, "mode": "overwrite", "at": 20, "track": "V1"}));
    ok(&app, "track", json!({"op": "add", "kind": "video"}));
    let a = one(ok(&app, "place", json!({"source": {"kind": "adjustment", "duration": 2}, "mode": "overwrite", "at": 20, "track": "V2"})), "video");
    ok(&app, "fx", json!({"op": "add", "target": a, "type": "gaussian_blur", "values": {"radius": 30}}));
    ok(&app, "param_set", json!({"target": format!("node:{}/1", &a[5..]), "values": {"exposure": 1}}));
    clips.push(("adjustment", a));
    clips.push(("sound", one(ok(&app, "place", json!({"source": {"media": of("tone"), "in": 1, "out": 3}, "mode": "overwrite", "at": 0, "audio_track": "A1"})), "audio")));
    clips.push(("compound sound", one(ok(&app, "place", json!({"source": {"kind": "compound", "timeline": inner, "in": 1, "out": 3, "video": false}, "mode": "overwrite", "at": 10, "audio_track": "A1"})), "audio")));
    ok(&app, "subtitle", json!({"op": "add", "text": "sub", "at": 0, "dur": 2}));
    let s = app.project().active().unwrap().subs[0].clips[0].id;
    clips.push(("subtitle", format!("clip:{s}")));
    Stage { app, dir, clips, _home }
}
fn other(s: &ParamSchema, d: &pn_model::ParamDef, now: &Value) -> Vec<Value> {
    let _ = s;
    match d.ty {
        ParamType::Bool => vec![json!(!now.as_bool().unwrap_or(false))],
        ParamType::Choice => d.choices.iter().filter(|c| **c != now.as_str().unwrap_or("")).take(3).map(|c| json!(c)).collect(),
        ParamType::Str if d.id == "color_space" => vec![json!("nlog")],
        ParamType::Str => vec![json!("x")],
        t => {
            let (lo, hi) = (d.smin.max(d.min) as f64, d.smax.min(d.max) as f64);
            let at = |k: f64| { let x = ((lo + (hi - lo) * k) * 1000.0).round() / 1000.0; if t == ParamType::Int { json!(x.round() as i64) } else { json!(x) } };
            [0.7, 0.2].into_iter().map(|k| if t.comps() > 1 { Value::Array((0..t.comps()).map(|_| at(k)).collect()) } else { at(k) }).collect()
        }
    }
}
/// What is shown in and around a clip, and what is heard there.
fn seen(app: &App, from: f64, to: f64) -> (Vec<u64>, String) {
    let at: Vec<f64> = [0.08, 0.2, 0.5, 0.8, 0.96].iter().map(|k| from + (to - from) * k).collect();
    let pics = call(app, "person", "frame_get", json!({"op": "grid", "at": at, "width": 512, "format": "png"})).map(|x| x.1).unwrap_or_default();
    let l = call(app, "person", "audio_measure", json!({"op": "loudness", "from": from, "to": to})).map(|x| x.0.to_string()).unwrap_or_else(|e| format!("{e:#}"));
    let f = call(app, "person", "audio_measure", json!({"op": "loudness", "from": from, "to": from + 0.4})).map(|x| x.0.to_string()).unwrap_or_else(|e| format!("{e:#}"));
    let sp = call(app, "person", "audio_measure", json!({"op": "spectrum", "from": from, "to": to})).map(|x| x.0.to_string()).unwrap_or_default();
    (pics, l + &f + &sp)
}
/// Taken by an agent is what has an effect, and nothing else. (Footage is a movie, which no test makes without an encoder: what is of it alone, retime and
/// the stabilisation, is refused here for what is none.)
#[test]
fn what_is_taken_has_an_effect() {
    // of the clip as an object, not of its picture or sound
    const OWN: &[&str] = &["name", "label", "note", "role", "keys_go"];
    let st = stage("clips");
    let app = &st.app;
    let (mut n, mut seen_effects, mut bad) = (0, 0, vec![]);
    for (kind, c) in &st.clips {
        // so that what depends on something else can have an effect
        for v in [json!({"speed": 0.8}), json!({"position": {"keys": [{"t": 0, "v": [0, 0], "interp": "linear"}, {"t": 2, "v": [50, 10], "interp": "linear"}]}}), json!({"zoom": [1.3, 1.1]}), json!({"rotation": 12}), json!({"crop": if *kind == "title" { [44, 30, 3, 2] } else { [6, 4, 3, 2] }}), json!({"fade_in": 0.6}), json!({"fade_out": 0.6}), json!({"opacity": 80}), json!({"volume": -3}), json!({"upscale": "2x"})] {
            let _ = call(app, "person", "param_set", json!({"target": c, "values": v}));
        }
        let k = app.project().sequences.values().find_map(|s| s.clip(c[5..].parse().unwrap()).cloned()).unwrap();
        let (from, to) = (k.start.secs(), k.end().secs());
        let mut base = seen(app, from, to);
        let mut done = std::collections::HashSet::new();
        for s in [schemas::clip_video(), schemas::clip_audio(), pn_commands::tools::objects::clip()] {
            for d in s.defs.iter().filter(|d| done.insert(d.id)) {
                // (where a sound is in a field has an effect once it is in one, and its pan has none then)
                if d.id == "field_azimuth" && kind.contains("sound") {
                    ok(app, "param_set", json!({"target": c, "values": {"field_on": true}}));
                    base = seen(app, from, to);
                }
                // (of a sound the height, of a picture the tilt)
                let (s, d) = if d.id == "pitch" && kind.contains("sound") { (schemas::clip_audio(), schemas::clip_audio().def("pitch").unwrap()) } else { (s, d) };
                n += 1;
                let now = call(app, "person", "param_get", json!({"target": c, "params": [d.id]})).map(|x| x.0).unwrap_or_default();
                let now = now.pointer("/params/0/value").cloned().unwrap_or(Value::Null);
                let (mut effect, mut taken, mut why) = (false, false, String::new());
                for v in other(s, d, &now) {
                    let rev = app.engine.doc.revision();
                    if call(app, "person", "param_set", json!({"target": c, "values": {d.id: v}})).is_ok() {
                        effect |= seen(app, from, to) != base;
                        if app.engine.doc.revision() != rev {
                            app.engine.doc.undo();
                        }
                    }
                    for (tool, a) in [("param_set", json!({"target": c, "values": {d.id: v}, "dry_run": true})), ("param_set", json!({"targets": [c], "values": {d.id: {"add": 0.1}}, "dry_run": true}))] {
                        // (a switch has no sum)
                        if a["values"][d.id].is_object() && !matches!(d.ty, ParamType::Float | ParamType::Angle | ParamType::Int | ParamType::Vec2 | ParamType::Vec4) {
                            continue;
                        }
                        match call(app, "agent:t", tool, a) {
                            Ok(_) => taken = true,
                            Err(e) => why = format!("{e:#}"),
                        }
                    }
                }
                seen_effects += effect as usize;
                // (this still is too small for the model of the system, which says so: the picture is the same by both)
                if OWN.contains(&d.id) || *kind == "still" && d.id == "upscale_by" {
                    if !taken {
                        bad.push(format!("{kind}: {} is refused: {why}", d.id))
                    }
                } else if effect != taken {
                    bad.push(format!("{kind}: {}.{} has {} effect and is {}: {why}", s.id, d.id, if effect { "an" } else { "no" }, if taken { "taken" } else { "refused" }))
                } else if !taken && !why.contains(d.id) {
                    bad.push(format!("{kind}: {} is refused without its name: {why}", d.id))
                }
            }
        }
    }
    assert!(bad.is_empty() && n > 300 && seen_effects > 130, "{n} {seen_effects} {:#?}", bad);
}
/// The same of tracks: what is of sound is taken on tracks that have sound, and is heard there.
#[test]
fn what_is_of_sound_is_taken_on_tracks_of_sound() {
    let st = stage("tracks");
    let app = &st.app;
    // every stage on, so that its numbers are heard
    for v in [json!({"eq_on": true, "gate_on": true, "comp_on": true, "lim_on": true}), json!({"gate_threshold": -12, "comp_threshold": -24, "lim_ceiling": -10}), json!({"eq1_type": "bell", "eq2_type": "bell", "eq3_type": "bell", "eq4_type": "bell", "eq5_type": "bell", "eq6_type": "bell"})] {
        ok(app, "param_set", json!({"target": "track:A1", "values": v}));
    }
    // (in stereo a place in the room is refused, with what would give it one)
    let e = call(app, "agent:t", "param_set", json!({"target": "track:A1", "values": {"pan_depth": 10}})).unwrap_err();
    assert!(format!("{e:#}").contains("5.1"), "{e:#}");
    ok(app, "track", json!({"op": "set", "track": "master", "values": {"format": "5.1"}}));
    let e = call(app, "agent:t", "param_set", json!({"target": "master", "values": {"pan_depth": 10}})).unwrap_err();
    assert!(format!("{e:#}").contains("pan_depth"), "{e:#}");
    let mut bad = vec![];
    for d in schemas::track_audio().defs {
        for (t, sound) in [("track:A1", true), ("track:V1", false), ("track:S1", false)] {
            for v in other(schemas::track_audio(), d, &Value::Null).into_iter().take(1) {
                // (a track that it listens to)
                let listens = pn_model::duck::LISTENS.iter().any(|l| l.0 == d.id);
                let v = if listens { json!("A1") } else { v };
                let r = call(app, "agent:t", "param_set", json!({"target": t, "values": {d.id: v}, "dry_run": true}));
                match (sound, r) {
                    (true, Ok(_)) => {}
                    (true, Err(e)) if listens && ["duck under itself", "cannot be its own key"].iter().any(|w| format!("{e:#}").contains(w)) => {}
                    (false, Err(e)) if format!("{e:#}").contains(d.id) && format!("{e:#}").contains("sound") => {}
                    (_, r) => bad.push(format!("{t}.{}: {:?}", d.id, r.map(|x| x.0))),
                }
                let k = call(app, "agent:t", "keyframe", json!({"op": "add", "target": t, "param": d.id, "at": 1, "value": v, "dry_run": true}));
                if !sound && !k.is_err_and(|e| format!("{e:#}").contains("sound")) {
                    bad.push(format!("{t}.{}: a key is taken", d.id))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Windows: by their shape.
#[test]
fn what_a_window_has_changes_it() {
    let st = stage("windows");
    let app = &st.app;
    let c = &st.clips[1].1;
    let k = app.project().sequences.values().find_map(|s| s.clip(c[5..].parse().unwrap()).cloned()).unwrap();
    let (from, to) = (k.start.secs(), k.end().secs());
    let node = format!("node:{}/1", &c[5..]);
    ok(app, "param_set", json!({"target": node, "values": {"exposure": 1.5}}));
    let (mut n, mut bad) = (0, vec![]);
    for shape in ["circle", "linear", "polygon", "bezier", "gradient"] {
        let rev = app.engine.doc.revision();
        let o = ok(app, "grade_node", json!({"op": "window_add", "clip": c, "shape": shape}));
        let w = o.to_string().split(|c: char| !(c.is_alphanumeric() || c == ':')).find(|x| x.starts_with("window:")).unwrap().to_string();
        let _ = call(app, "person", "param_set", json!({"target": w, "values": {"center": [0.45, 0.4]}}));
        let pics = |app: &App| seen(app, from, to).0;
        let base = pics(app);
        for (s, d) in schemas::window().defs.iter().map(|d| (schemas::window(), d)).chain(pn_commands::tools::objects::window().defs.iter().map(|d| (pn_commands::tools::objects::window(), d))) {
            n += 1;
            let now = call(app, "person", "param_get", json!({"target": w, "params": [d.id]})).map(|x| x.0).unwrap_or_default();
            let now = now.pointer("/params/0/value").or(now.pointer("/own/params/0/value")).cloned().unwrap_or(Value::Null);
            let (mut effect, mut taken, mut why) = (false, false, String::new());
            for v in other(s, d, &now) {
                let rev = app.engine.doc.revision();
                if call(app, "person", "param_set", json!({"target": w, "values": {d.id: v}})).is_ok() {
                    effect |= pics(app) != base;
                    if app.engine.doc.revision() != rev {
                        app.engine.doc.undo();
                    }
                }
                match call(app, "agent:t", "param_set", json!({"target": w, "values": {d.id: v}, "dry_run": true})) {
                    Ok(_) => taken = true,
                    Err(e) => why = format!("{e:#}"),
                }
            }
            if effect != taken && d.id != "name" {
                bad.push(format!("{shape}: {} has {} effect and is {}: {why}", d.id, if effect { "an" } else { "no" }, if taken { "taken" } else { "refused" }))
            }
        }
        while app.engine.doc.revision() > rev && app.engine.doc.history().len() > 3 && app.project().sequences.values().any(|s| s.clip(c[5..].parse().unwrap()).is_some_and(|c| c.grade.iter().any(|g| g.nodes.iter().any(|n| !n.windows.is_empty())))) {
            app.engine.doc.undo();
        }
    }
    assert!(bad.is_empty() && n > 50, "{n} {bad:#?}");
}
/// Tracks and the main output: every parameter of their strips is heard where it is taken, with its stage on; with it off that is said.
#[test]
fn what_a_strip_has_is_heard() {
    let st = stage("strips");
    let app = &st.app;
    let c = st.clips.iter().find(|c| c.0 == "sound").unwrap().1.clone();
    // a sound that comes and goes, and one that is louder in its middle, to duck under
    ok(app, "param_set", json!({"target": c, "values": {"volume": {"keys": [{"t": 0, "v": -40}, {"t": 0.3, "v": -40}, {"t": 0.4, "v": 6}, {"t": 1.0, "v": 6}, {"t": 1.05, "v": -25}, {"t": 2, "v": -25}]}}}));
    ok(app, "track", json!({"op": "add", "kind": "audio"}));
    let m = app.project().media.values().find(|m| m.info.has_video()).map(|m| m.id);
    let tone = app.project().media.values().find(|x| Some(x.id) != m).unwrap().id;
    let other_sound = ok(app, "place", json!({"source": {"media": format!("media:{tone}"), "in": 3, "out": 5}, "mode": "overwrite", "at": 0, "audio_track": "A2"}))["audio"][0].clone();
    ok(app, "param_set", json!({"target": other_sound, "values": {"volume": {"keys": [{"t": 0, "v": -60}, {"t": 0.5, "v": -60}, {"t": 0.6, "v": 0}, {"t": 1.2, "v": 0}, {"t": 1.3, "v": -60}]}}}));
    let on = json!({"eq_on": true, "gate_on": true, "comp_on": true, "lim_on": true, "gate_threshold": -20, "gate_range": 20, "comp_threshold": -24, "comp_makeup": 6, "lim_ceiling": -14});
    let bands: serde_json::Map<String, Value> = (1..=6).flat_map(|n| [(format!("eq{n}_type"), json!("bell")), (format!("eq{n}_gain"), json!(4)), (format!("eq{n}_freq"), json!(300 + 100 * n))]).collect();
    let heard = |app: &App| { let s = seen(app, 0.0, 2.0).1; let t = call(app, "person", "audio_measure", json!({"op": "loudness", "from": 0.3, "to": 1.0})).unwrap().0.to_string(); let u = call(app, "person", "audio_measure", json!({"op": "loudness", "from": 1.0, "to": 1.9})).unwrap().0.to_string(); s + &t + &u };
    let mut bad = vec![];
    ok(app, "audio_bus", json!({"op": "add", "name": "sub", "sources": ["A1"]}));
    for t in ["track:A1", "master", "bus:B1"] {
        let start = app.project();
        ok(app, "param_set", json!({"target": t, "values": on}));
        ok(app, "param_set", json!({"target": t, "values": bands}));
        if t != "master" {
            ok(app, "param_set", json!({"target": t, "values": {"duck_on": true, "duck_source": "A2", "duck_amount": 30, "duck_threshold": -60}}));
        }
        let base = heard(app);
        for d in schemas::track_audio().defs {
            let now = call(app, "person", "param_get", json!({"target": t, "params": [d.id]})).map(|x| x.0).unwrap_or_default();
            let now = now.pointer("/params/0/value").or(now.pointer("/own/params/0/value")).cloned().unwrap_or(Value::Null);
            let (mut effect, mut taken) = (false, false);
            for v in other(schemas::track_audio(), d, &now).into_iter().chain([json!(if d.unit == "ms" { 400.0f64.min(d.max as f64) } else { d.min as f64 })]) {
                let v = if pn_model::duck::LISTENS.iter().any(|l| l.0 == d.id) { json!("A2") } else { v };
                let p = app.project();
                if call(app, "person", "param_set", json!({"target": t, "values": {d.id: v}})).is_ok() {
                    effect |= heard(app) != base;
                    if app.project() != p {
                        app.engine.doc.undo();
                    }
                }
                assert!(app.project() == p, "{t}.{}", d.id);
                taken |= call(app, "agent:t", "param_set", json!({"target": t, "values": {d.id: v}, "dry_run": true})).is_ok();
                if effect && taken {
                    break;
                }
            }
            // (the source is named by what it is; the whole mix turned over has the same loudness and peaks, and is turned over)
            if effect != taken && d.id != "duck_source" && (t == "track:A1" || d.id != "phase") {
                bad.push(format!("{t}.{} has {} effect and is {}", d.id, if effect { "an" } else { "no" }, if taken { "taken" } else { "refused" }))
            }
        }
        while app.project() != start {
            assert!(app.engine.doc.undo(), "back to the beginning");
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The strip of a picture track, and of one of subtitles: whatever is set there changes neither the picture nor the sound, with every stage on.
#[test]
fn what_a_track_without_sound_has_is_not_heard() {
    let st = stage("silent");
    let app = &st.app;
    ok(app, "track", json!({"op": "add", "kind": "audio"}));
    // (a track of subtitles has no strip that could be set: its parameters are the style of its captions. A film of before may have one)
    let refused = call(app, "person", "param_set", json!({"target": "track:S1", "values": {"eq_on": true, "volume": -6}})).unwrap_err().to_string();
    assert!(refused.contains("unknown parameter(s) eq_on, volume"), "{refused}");
    let of_before = |v: Value| {
        app.engine.doc.edit("Strip", "", |p| {
            let (seq, id) = (p.active_sequence, p.active().context("no timeline")?.subs[0].id);
            let x = p.track_mut(seq, id)?;
            v.as_object().unwrap().iter().try_for_each(|(k, v)| x.audio.set_json(schemas::track_audio(), k, v, None))
        })
    };
    let person = |t: &str, v: Value| if t == "track:S1" { of_before(v) } else { call(app, "person", "param_set", json!({"target": t, "values": v})).map(drop) };
    let (mut n, mut bad) = (0, vec![]);
    for t in ["track:V1", "track:S1"] {
        person(t, json!({"eq_on": true, "gate_on": true, "comp_on": true, "lim_on": true, "gate_threshold": -12, "comp_threshold": -24, "lim_ceiling": -20})).unwrap();
        let base = seen(app, 0.0, 2.0);
        for d in schemas::track_audio().defs {
            for v in other(schemas::track_audio(), d, &Value::Null) {
                let v = if pn_model::duck::LISTENS.iter().any(|l| l.0 == d.id) { json!("A1") } else { v };
                let p = app.project();
                if person(t, json!({d.id: v})).is_err() {
                    continue;
                }
                n += (app.project() != p) as usize;
                if seen(app, 0.0, 2.0) != base {
                    bad.push(format!("{t}.{} = {v} has an effect", d.id))
                }
                if app.project() != p {
                    app.engine.doc.undo();
                }
            }
        }
    }
    assert!(bad.is_empty() && n > 80, "{n}: {bad:#?}");
}
