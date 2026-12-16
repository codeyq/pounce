//! `mcp-params`: every parameter of every kind of object, by its address, as an agent reads and sets it: what is set is read; at a time; relative;
//! for many targets in one call and one step. The list of parameters is the one that param_get(all=true) gives, so that nothing is left out here.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::sync::Arc;

#[path = "common/style_model.rs"]
mod style_model;

struct Kit {
    app: Arc<App>,
    /// What can be addressed, one of each kind, and of every effect, transition and generator.
    targets: Vec<String>,
    /// Three clips of the same kind.
    three: Vec<String>,
    /// A library of its own, which has a network for the age of faces (the effect face_age is refused without one).
    _home: Home,
}
/// A network for the age of faces that changes nothing (`pn_vision::forms::Form`).
fn ages(home: &Home) -> std::path::PathBuf {
    use pn_vision::nets::{For, Manifest, Package, Words, sha256};
    let numbers = pn_vision::forms::halves(&vec![0.0; 4 * 4 * 9 + 4]);
    let licence = "Anybody may use it for anything.".to_string();
    let form = pn_vision::forms::Form { side: 16, steps: vec![[4, 4]], ..Default::default() };
    let manifest = Manifest {
        pounce_network: 1, id: "somebody.ages".into(), name: Words { en: "Ages".into(), zh: String::new() }, version: "1".into(), is_for: For::FaceAge.id().into(), by: "Somebody".into(),
        made_of: String::new(), licence: "Free".into(), licence_sha256: sha256(licence.as_bytes()), bytes: numbers.len() as u64, sha256: sha256(&numbers), needs: Default::default(), form,
    };
    let f = home.path().join("ages.pouncenet");
    std::fs::write(&f, Package { manifest, is_for: For::FaceAge, numbers, licence }.write().unwrap()).unwrap();
    f
}
fn kit() -> Kit {
    let r = FrameRate::new(25, 1);
    let dur = Time::SECOND * 60;
    let mut p = Project { name: "p".into(), ..Default::default() };
    let video = VideoStream { codec: "h264".into(), width: 64, height: 64, rate: r, frames: 1500, duration: dur, par: 1.0, ..Default::default() };
    let audio = AudioStream { sample_rate: 48000, channels: 2, duration: dur, ..Default::default() };
    let info = MediaInfo { duration: dur, video: vec![video], audio: vec![audio], ..Default::default() };
    let media = p.add_media(MediaItem { name: "m".into(), path: "/m".into(), offline: true, info, ..Default::default() });
    let s = edit::new_sequence(&mut p, "one", r, 64, 64, 3, 2).unwrap();
    p.active_sequence = s;
    let src = edit::SourceSpec { media, src_in: Some(Time::SECOND), src_out: Some(Time::SECOND * 5), ..Default::default() };
    let placed: Vec<_> = (0..4).map(|_| edit::place(&mut p, s, &src, edit::PlaceMode::Append, Time::ZERO, None, None, None).unwrap()).collect();
    pn_commands::doors::with_all(); // what this version holds back is tested as if it were there
    let app = App::new(Engine::new());
    app.engine.doc.reset(p);
    let _home = Home::new();
    let ages = ages(&_home);
    let mut k = Kit { app, targets: vec![], three: vec![], _home };
    k.ok("model", json!({"op": "install", "path": ages}));
    // (and style transfer by a model)
    let style = style_model::file(k._home.path());
    k.ok("model", json!({"op": "install", "path": style}));
    let (v, a) = (format!("clip:{}", placed[0].video[0]), format!("clip:{}", placed[0].audio[0]));
    k.three = placed[1..].iter().map(|x| format!("clip:{}", x.video[0])).collect();
    let mut t = vec![v.clone(), a.clone(), format!("media:{media}"), "project".into(), format!("timeline:{s}"), "master".into(), "track:V1".into(), "track:A1".into(), "job:0".into()];
    let vid: Id = v[5..].parse().unwrap();
    k.ok("grade_node", json!({"op": "add", "clip": v, "kind": "corrector"}));
    k.ok("grade_node", json!({"op": "window_add", "clip": v}));
    k.ok("marker", json!({"op": "add", "at": 1, "name": "m", "role": "chapter"}));
    k.ok("media_set", json!({"op": "bin_create", "name": "b"}));
    k.ok("transition", json!({"op": "set", "clips": [k.three[0]], "edge": "head", "type": "cross_dissolve", "dur": 1}));
    let title = k.ok("title", json!({"op": "add", "text": "t", "at": 30, "dur": 2}))["clip"].as_str().unwrap().to_string();
    let now = k.app.project();
    let q = now.seq(s).unwrap();
    let g = q.clip(vid).unwrap().grade.clone().unwrap();
    t.extend(g.nodes.iter().filter(|n| n.kind == NodeType::Corrector).map(|n| format!("node:{vid}/{}", n.id)));
    t.extend(g.nodes.iter().flat_map(|n| &n.windows).map(|w| format!("window:{}", w.id)));
    t.extend([format!("title:{}", &title[5..]), format!("marker:{}", q.markers[0].id), format!("bin:{}", now.bins.iter().find(|b| b.name == "b").unwrap().id), format!("transition:{}.head", &k.three[0][5..])]);
    for (i, g) in schemas::GENERATORS.iter().enumerate() {
        // (one that is only heard goes to a track of sound)
        let heard = schemas::sound_alone(g.id);
        let track = if heard { "audio_track" } else { "track" };
        let o = k.ok("place", json!({"source": {"kind": "generator", "generator": g.id, "duration": 1}, "mode": "overwrite", "at": 100 + 2 * i, track: if heard { "A1" } else { "V3" }}));
        // (one that is only heard has a clip of sound)
        let Some(x) = o["video"][0].as_str().or(o["audio"][0].as_str()) else { panic!("{}: {o}", g.id) };
        t.push(format!("generator:{}", &x[5..]));
    }
    for x in schemas::VIDEO_FX.iter() {
        t.push(k.ok("fx", json!({"op": "add", "target": v, "type": x.id, "domain": "video"}))["fx"][0].as_str().unwrap().to_string())
    }
    for x in schemas::AUDIO_FX.iter() {
        t.push(k.ok("fx", json!({"op": "add", "target": "track:A1", "type": x.id, "domain": "audio"}))["fx"][0].as_str().unwrap().to_string())
    }
    k.targets = t;
    k
}
impl Kit {
    fn run(&self, tool: &str, a: Value) -> Result<Value> {
        pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a)).map(|o| o.json)
    }
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.run(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    /// Every parameter of an object as it is described.
    fn all(&self, target: &str) -> Vec<Value> {
        let o = self.ok("param_get", json!({"target": target, "all": true}));
        let of = |v: &Value| v["params"].as_array().cloned().unwrap_or_default();
        let mut out = of(&o);
        out.extend(o["sets"].as_array().into_iter().flatten().flat_map(of));
        out.extend(of(&o["own"]));
        out
    }
    fn value(&self, target: &str, id: &str, at: Option<f64>) -> Value {
        let mut a = json!({"target": target, "params": [id]});
        if let Some(t) = at {
            a["at"] = json!(t)
        }
        let o = self.ok("param_get", a);
        let of = |v: &Value| v["params"].as_array().and_then(|l| l.iter().find(|x| x["id"] == id).map(|x| x["value"].clone()));
        of(&o).or_else(|| o["sets"].as_array()?.iter().find_map(of)).or_else(|| of(&o["own"])).unwrap_or_else(|| panic!("{target}.{id}: {o}"))
    }
}
fn near(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => (x.as_f64().unwrap() - y.as_f64().unwrap()).abs() <= 1e-4 * x.as_f64().unwrap().abs().max(1.0),
        (Value::Array(x), Value::Array(y)) => x.len() == y.len() && x.iter().zip(y).all(|(x, y)| near(x, y)),
        _ => a == b,
    }
}
/// Another value than the one it has, in its range.
fn other(d: &Value) -> Option<Value> {
    let (lo, hi) = (d["min"].as_f64(), d["max"].as_f64());
    let num = |now: f64, whole: bool| {
        let (lo, hi) = (lo.unwrap_or(0.0), hi.unwrap_or(1.0));
        let x = if (now - (lo + (hi - lo) * 0.25)).abs() > (hi - lo) * 0.01 { lo + (hi - lo) * 0.25 } else { lo + (hi - lo) * 0.5 };
        if whole { json!(x.round() as i64) } else { json!((x * 1000.0).round() / 1000.0) }
    };
    let whole = d["type"] == "int" || d["type"] == "integer";
    Some(match (&d["value"], &d["choices"]) {
        (now, Value::Array(c)) => c.iter().find(|c| *c != now && c.as_str().is_some_and(|c| !c.is_empty())).cloned()?,
        (Value::Bool(b), _) => json!(!b),
        (Value::Number(n), _) => num(n.as_f64()?, whole),
        // free text; other texts name something
        (Value::String(_), _) if d["id"] == "note" => json!("other words"),
        (Value::Array(v), _) if v.iter().all(Value::is_number) && !v.is_empty() && lo.is_some() => Value::Array(v.iter().map(|x| num(x.as_f64().unwrap(), whole)).collect()),
        _ => return None,
    })
}
/// What an agent is not offered by `param_get(all=true)`, because it can have no effect there (crates/commands/src/applies.rs; a person sees it, as the
/// window shows it). That none of these has an effect is measured in effects.rs: `what_is_taken_has_an_effect` (clips), `what_a_strip_has_is_heard` (the
/// main output), `what_a_track_without_sound_has_is_not_heard` (picture tracks). A parameter that is lost by mistake is not in this list.
const NOT_OFFERED: &[(&str, &str)] = &[
    // of sound, on a clip that is a picture: its sound is the clip on the audio track
    // (and of everything around, of both eyes, of depth: this footage has none)
    ("picture", "sphere look_yaw look_pitch look_roll look_fov aperture point convergence swap_eyes align_vertical align_roll align_zoom window_left window_right volume pan fade_in_curve fade_out_curve preserve_pitch stretch channel_mode channel_order alpha field_yaw field_pitch field_roll field_on field_azimuth field_elevation field_spread"),
    // of the frames of a picture, on a clip that is sound
    ("sound", "retime flow_range flow_quality freeze color_space range alpha field_yaw field_pitch field_roll"),
    // the main output has nothing to duck under or to listen to, and nothing to be late against
    ("master", "gate_key comp_key duck_on duck_source duck_amount duck_threshold duck_attack duck_release delay pan_depth divergence lfe"),
    // where it is in the room: the main output of this timeline is stereo
    ("track:A1", "pan_depth divergence lfe"),
    // of the mask of an outline: this window is a shape
    ("window", "matte_clean matte_grow matte_inout matte_clip shape"),
    // of the keyframes of its curves, which it has none of
    ("node", "curve_shape"),
    // the strip of a track of pictures: no sound goes through it
    ("track:V1", "pan_depth divergence lfe mute volume pan width phase eq_on eq1_type eq1_freq eq1_gain eq1_q eq2_type eq2_freq eq2_gain eq2_q eq3_type eq3_freq eq3_gain eq3_q eq4_type eq4_freq eq4_gain eq4_q \
        eq5_type eq5_freq eq5_gain eq5_q eq6_type eq6_freq eq6_gain eq6_q gate_on gate_threshold gate_range gate_attack gate_hold gate_release gate_key comp_key comp_on comp_threshold comp_ratio comp_knee \
        comp_attack comp_release comp_makeup comp_mix lim_on lim_ceiling lim_release duck_on duck_source duck_amount duck_threshold duck_attack duck_release delay"),
];
/// What cannot be set to the other value that this test tries, and why.
const REFUSED: &[(&str, &str)] = &[
    ("picture.fade_in", "clip length"), ("picture.fade_out", "clip length"), ("sound.fade_in", "clip length"), ("sound.fade_out", "clip length"),
    ("project.mode", "nothing to inherit"), ("timeline.drop_frame", "29.97"), ("timeline.sphere", "twice as wide"), ("timeline.vr180", "as wide as high"),
    // (chapter was just set to false: chapters.rs sets it)
    ("marker.thumbnail", "no chapter"),
];
/// Parameters that are set, and those that have no other value in the list (texts, files, addresses: `texts_files_and_addresses_are_set_and_read`). Exactly:
/// who adds a parameter, an effect or a target counts it here; who finds fewer has lost one.
// (a DCP of a job: package, dcp_standard, dcp_format, content_kind, reel_minutes are set; subtitle_font and base_package are names of files)
// (j2k_bits; and of a movie at another rate, rate_change; of packages for stores, store_textless is set, master_package, store_provider and store_title are texts)
// (two switches of a node that photographs have, the method of dehaze and of clarity, and two that came before them)
// (texture, clarity, dehaze and grain of two nodes)
// (credentials and encryption of a job, and the name that its credentials say)
// (the right eye's alignment and floating windows of a clip are of a timeline of both eyes: not offered in a flat one; the apparent age of four faces, its mask, its mix and whether it is on)
// (what keys and curves of hue of two nodes go by)
// (and their tones)
// (the second term of a clip's lens)
const SET: usize = 1893;
const NO_OTHER_VALUE: usize = 113;
impl Kit {
    /// What a target is, for the lists.
    fn sort(&self, t: &str) -> String {
        match t {
            _ if *t == self.targets[0] => "picture".into(),
            _ if *t == self.targets[1] => "sound".into(),
            _ => if t.starts_with("track:") { t } else { t.split(':').next().unwrap_or(t) }.into(),
        }
    }
    /// Every parameter as a person has it.
    fn whole(&self, t: &str) -> Vec<String> {
        let o = pn_gpu::autorelease(|| self.app.call(&Ctx { actor: "person", ..Ctx::none() }, "param_get", json!({"target": t, "all": true}))).unwrap().json;
        let of = |v: &Value| v["params"].as_array().into_iter().flatten().map(|d| d["id"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        let mut out = of(&o);
        out.extend(o["sets"].as_array().into_iter().flatten().flat_map(of));
        out.extend(of(&o["own"]));
        out
    }
}
/// What is not offered is exactly what can have no effect, by name, and it is refused by name.
#[test]
fn what_is_not_offered_is_listed() {
    let k = kit();
    let mut bad = vec![];
    for t in &k.targets {
        let (sort, offered) = (k.sort(t), k.all(t).iter().map(|d| d["id"].as_str().unwrap().to_string()).collect::<Vec<_>>());
        let mut gone: Vec<String> = k.whole(t).into_iter().filter(|x| !offered.contains(x)).collect();
        gone.sort();
        let mut listed: Vec<String> = NOT_OFFERED.iter().find(|x| x.0 == sort).map_or(vec![], |x| x.1.split_whitespace().map(String::from).collect());
        listed.sort();
        if gone != listed {
            let of = |a: &[String], b: &[String]| a.iter().filter(|x| !b.contains(x)).cloned().collect::<Vec<_>>();
            bad.push(format!("{t} ({sort}): not offered and not in the list: {:?}; in the list and offered: {:?}", of(&gone, &listed), of(&listed, &gone)))
        }
        let mut once = offered.clone();
        once.sort();
        once.dedup();
        if once.len() != offered.len() {
            bad.push(format!("{t}: a parameter is offered twice"))
        }
        for id in &listed {
            match k.run("param_set", json!({"target": t, "values": {id: 1}, "dry_run": true})) {
                Err(e) if format!("{e:#}").contains(id.as_str()) => {}
                r => bad.push(format!("{t}.{id}: {r:?}")),
            }
            if !k.run("param_get", json!({"target": t, "params": [id]})).is_err_and(|e| format!("{e:#}").contains(id.as_str())) {
                bad.push(format!("{t}.{id} is read"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
#[test]
fn what_is_set_is_read() {
    let k = kit();
    let (mut set, mut left): (usize, Vec<String>) = (0, vec![]);
    let mut refused: Vec<(String, String)> = vec![];
    for t in &k.targets {
        let all = k.all(t);
        // (a generator may have none: bars, noise)
        let none = t.strip_prefix("generator:").and_then(|c| c.parse().ok()).and_then(|c: Id| k.app.project().sequences.values().find_map(|s| s.clip(c).map(|c| c.generator.clone()))).is_some_and(|g| schemas::generator(&g).unwrap().defs.is_empty());
        assert!(all.is_empty() == none, "{t} has {} parameters", all.len());
        for d in &all {
            let id = d["id"].as_str().unwrap();
            let at = format!("{t}.{id}");
            let Some(v) = other(d) else {
                left.push(format!("{at} = {}", d["value"]));
                continue;
            };
            let rev = k.app.engine.doc.revision();
            // (of photographs, highlights have switched on that they keep white and black)
            let before = if ["keep_ends", "slice_even", "keep_hue", "spare_skin", "qual_seen", "hue_bright", "tone_seen"].contains(&id) { k.value(t, id, None) } else { d["value"].clone() };
            match k.run("param_set", json!({"target": t, "values": {id: v}})) {
                Ok(o) => {
                    let now = k.value(t, id, None);
                    let told = o["clamped"].is_array() || o["warnings"].is_array();
                    assert!(near(&now, &v) || told, "{at}: {v} was set, {now} is read, and nothing is said: {o}");
                    // one address is one parameter: by its own address it is the same
                    assert!(near(&k.ok("param_get", json!({"target": format!("{t}.{id}")})).pointer("/params/0/value").cloned().unwrap_or(now.clone()), &now), "{at}");
                    assert!(k.app.engine.doc.revision() > rev || now == before, "{at}");
                    set += 1;
                    // a lock would be in the way of the rest
                    if id == "locked" {
                        k.ok("param_set", json!({"target": t, "values": {id: d["value"]}}));
                    }
                }
                // what does not go now says why, and nothing changes
                Err(e) => {
                    assert!(format!("{e:#}").len() > 12 && k.app.engine.doc.revision() == rev, "{at} = {v}: {e:#}");
                    refused.push((format!("{}.{id}", k.sort(t)), format!("{e:#}")))
                }
            }
        }
    }
    let listed = refused.len() == REFUSED.len() && REFUSED.iter().zip(&refused).all(|(l, r)| l.0 == r.0 && r.1.contains(l.1));
    assert!(listed, "refused: {refused:#?}");
    assert_eq!((set, left.len()), (SET, NO_OTHER_VALUE), "set, and without another value: {left:#?}");
}
#[test]
fn at_a_time_relative_and_for_many() {
    let k = kit();
    let steps = || k.app.engine.doc.history().len();
    // many targets, one step
    let n = steps();
    k.ok("param_set", json!({"targets": k.three, "values": {"opacity": 40}}));
    assert_eq!(steps(), n + 1);
    for c in &k.three {
        assert!(near(&k.value(c, "opacity", None), &json!(40)), "{c}");
    }
    // relative to what each has
    for (i, c) in k.three.iter().enumerate() {
        k.ok("param_set", json!({"target": c, "values": {"opacity": 10 * (i + 1)}}));
    }
    k.ok("param_set", json!({"targets": k.three, "values": {"opacity": {"add": 5}}}));
    let read = |id: &str| k.three.iter().map(|c| k.value(c, id, None)).collect::<Vec<_>>();
    assert!(near(&json!(read("opacity")), &json!([15, 25, 35])), "{:?}", read("opacity"));
    k.ok("param_set", json!({"targets": k.three, "values": {"opacity": {"mul": 2}}}));
    assert!(near(&json!(read("opacity")), &json!([30, 50, 70])), "{:?}", read("opacity"));
    // one part of a pair, by its name
    k.ok("param_set", json!({"targets": k.three, "values": {"position": [7, 8]}}));
    k.ok("param_set", json!({"targets": k.three, "values": {"position": {"y": 40}}}));
    assert!(read("position").iter().all(|p| near(p, &json!([7, 40]))), "{:?}", read("position"));
    // all or nothing: one target that is wrong, and no one changes
    let before = k.app.project();
    let mut bad = k.three.clone();
    bad.push("clip:99999".into());
    assert!(k.run("param_set", json!({"targets": bad, "values": {"opacity": 1}})).is_err());
    assert!(k.app.project() == before);
    // at a time: keys on every target at its own place, read between them
    let c = &k.three[0];
    let start = k.app.project().sequences.values().find_map(|s| s.clip(c[5..].parse().unwrap()).map(|c| c.start.secs())).unwrap();
    k.ok("param_set", json!({"target": c, "values": {"rotation": {"keys": [{"t": 0, "v": 0, "interp": "linear"}, {"t": 2, "v": 90, "interp": "linear"}]}}}));
    for (t, want) in [(0.0, 0.0), (1.0, 45.0), (2.0, 90.0), (3.0, 90.0)] {
        assert!(near(&k.value(c, "rotation", Some(start + t)), &json!(want)), "at {t}: {}", k.value(c, "rotation", Some(start + t)));
    }
    k.ok("param_set", json!({"target": c, "values": {"rotation": 10}, "at": start + 1.0}));
    for (t, want) in [(0.0, 0.0), (0.4, 4.0), (1.0, 10.0), (2.0, 90.0)] {
        assert!(near(&k.value(c, "rotation", Some(start + t)), &json!(want)), "at {t}: {}", k.value(c, "rotation", Some(start + t)));
    }
    // null resets, keys and all
    k.ok("param_set", json!({"target": c, "values": {"rotation": null}}));
    assert!(near(&k.value(c, "rotation", Some(start + 2.0)), &json!(0)));
}
/// Numbers with their unit, and units that are none of its.
#[test]
fn units_are_checked() {
    let k = kit();
    let audio = k.targets[1].clone();
    k.ok("param_set", json!({"target": audio, "values": {"volume": "-6 dB"}}));
    assert!(near(&k.value(&audio, "volume", None), &json!(-6)));
    let c = &k.three[0];
    k.ok("param_set", json!({"target": c, "values": {"opacity": "50 %"}}));
    assert!(near(&k.value(c, "opacity", None), &json!(50)));
    for (t, id, v) in [(&audio, "volume", "3 px"), (c, "opacity", "5 dB"), (c, "rotation", "3 parsecs")] {
        let e = format!("{:#}", k.run("param_set", json!({"target": t, "values": {id: v}})).expect_err(v));
        assert!(e.contains(id) || e.contains(v), "{e}");
    }
}
/// What is a text, a file or an address: each is given something that it can be, and that is read. (Those of `NO_OTHER_VALUE`.)
#[test]
fn texts_files_and_addresses_are_set_and_read() {
    let k = kit();
    let d = std::env::temp_dir().join(format!("pn-params-wire-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("luts")).unwrap();
    let d = d.canonicalize().unwrap();
    let file = |n: &str| d.join(n).to_string_lossy().into_owned();
    std::fs::write(d.join("a.cube"), "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
    pn_media::save_image(&d.join("a.png"), &pn_media::Image { w: 8, h: 8, px: vec![[0.5, 0.5, 0.5, 1.0]; 64], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    std::fs::write(d.join("a.wav"), {
        // 100 ms of silence, mono
        let n = 4800u32 * 2;
        let mut b = b"RIFF".to_vec();
        b.extend((36 + n).to_le_bytes());
        b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        b.extend(48000u32.to_le_bytes());
        b.extend(96000u32.to_le_bytes());
        b.extend(b"\x02\0\x10\0data");
        b.extend(n.to_le_bytes());
        b.extend(vec![0u8; n as usize]);
        b
    })
    .unwrap();
    // something to listen to, to go through and to belong to
    k.ok("track", json!({"op": "add", "kind": "audio"}));
    k.ok("subtitle", json!({"op": "add", "text": "said", "at": 0, "dur": 1}));
    k.ok("audio_bus", json!({"op": "add", "name": "Voices"}));
    k.ok("audio_bus", json!({"op": "group", "name": "All", "sources": ["A2"]}));
    k.ok("color_manage", json!({"op": "trim", "target": "Qa 7", "values": {"output": "pq"}}));
    let cube = file("a.cube");
    let words = |sort: &str, id: &str| -> Vec<Value> {
        let v: Vec<String> = match (sort, id) {
            (_, "channel_order") => vec!["2 1".into(), "1".into()],
            (_, "keywords") => vec!["sea, rain".into()],
            ("job", "color_space") => vec!["rec709".into(), "p3d65".into(), "srgb".into()],
            (_, "color_space") => vec!["nlog".into()],
            (_, "lut" | "look" | "path" | "viewer_lut" | "feed_lut" | "scopes_lut" | "output_lut") => vec![cube.clone()],
            (_, "lut_input" | "lut_output" | "in_space" | "out_space" | "node_space") => vec!["rec709".into(), "linear".into(), "srgb".into()],
            (_, "proxy") => vec![file("a.png")],
            (_, "start_timecode") => vec!["10:00:00:00".into()],
            (_, "conform_rate" | "rate") => vec!["30".into()],
            (_, "working") => vec!["acescct".into(), "aces-cct".into(), "linear".into()],
            (_, "output") if sort.starts_with("track") => vec!["B1".into(), "Voices".into()],
            (_, "output") => vec!["p3-d65".into(), "srgb".into(), "rec709-g24".into(), "pq".into()],
            (_, "lut_dirs") => vec![file("luts")],
            (_, "duck_source" | "gate_key" | "comp_key") => vec!["A2".into()],
            (_, "group") => vec!["All".into(), "group:All".into()],
            ("job", "location") => vec![file("luts")],
            ("job", "metadata") => vec!["artist: Qa".into(), "artist=Qa".into()],
            ("job", "watermark" | "cover") => vec![file("a.png")],
            ("job", "audio_of") => vec!["A1".into(), "track:A1".into()],
            ("job", "burn_track") => vec!["S1".into(), "1".into()],
            ("job", "matte_of") => k.targets.iter().filter(|t| t.starts_with("node:")).cloned().collect(),
            ("node", "matte") => vec!["media:1".into()],
            ("title", "font") => vec!["Menlo".into(), "Helvetica".into()],
            ("title", "features") => vec!["liga 0".into(), "-liga".into(), "smcp".into()],
            ("title", "axes") => vec!["wght 500".into(), "wght=500".into()],
            ("title", "fill_stops") => vec!["0 #ff0000, 1 #0000ff".into(), "#ff0000 0, #0000ff 1".into()],
            (_, "ir") => vec![file("a.wav")],
            _ => vec!["Qa 7".into()],
        };
        v.into_iter().map(Value::from).collect()
    };
    let (mut n, mut bad) = (0, vec![]);
    for t in &k.targets {
        for p in k.all(t).iter().filter(|p| other(p).is_none()) {
            let (id, sort) = (p["id"].as_str().unwrap(), k.sort(t));
            let mut why = vec![];
            let mut done = false;
            // (which file it is, is asked for with what comes of it)
            if (&*sort, id) == ("media", "path") {
                let e = k.run("param_set", json!({"target": t, "values": {id: file("a.png")}})).unwrap_err();
                assert!(format!("{e:#}").contains("media_relink"), "{e:#}");
                n += 1;
                continue;
            }
            for v in words(&sort, id) {
                let rev = k.app.engine.doc.revision();
                match k.run("param_set", json!({"target": t, "values": {id: v}})) {
                    Err(e) => why.push(format!("{v}: {e:#}")),
                    Ok(o) => {
                        let now = k.value(t, id, None);
                        // (a space, a track and a font may be read by their own names)
                        let same = now == v || now != p["value"] && (o["warnings"].is_array() || ["output", "working", "group", "font", "color_space", "fill_stops", "features", "axes", "metadata", "audio_of", "burn_track"].contains(&id));
                        if !same || k.app.engine.doc.revision() == rev {
                            why.push(format!("{v} was set, {now} is read"));
                            continue;
                        }
                        // what is read can be set, and is that
                        let again = k.run("param_set", json!({"target": t, "values": {id: now}}));
                        if again.is_err() || k.value(t, id, None) != now {
                            why.push(format!("{now} is read and cannot be given back: {again:?}"));
                            continue;
                        }
                        done = true;
                        n += 1;
                        k.app.engine.doc.undo();
                        break;
                    }
                }
            }
            if !done {
                bad.push(format!("{sort}.{id}: {}", why.join(" | ")))
            }
        }
    }
    let _ = std::fs::remove_dir_all(d);
    assert!(bad.is_empty(), "{} of {}:\n{}", bad.len(), n + bad.len(), bad.join("\n"));
    assert!(n >= NO_OTHER_VALUE, "{n}");
}
