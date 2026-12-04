//! Expressions and modifiers (key-expressions, key-modifiers) through commands: set, read, taken away, refused; what is heard against the sound that is mixed; the same
//! number and the same picture whoever draws it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48_000;
const W: usize = 320;
const H: usize = 180;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
/// A timeline of 8 s at 25: a white square (clip:51, V1), another one (clip:52, V2), one sound track.
fn project() -> Project {
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    let square = |id: Id| {
        let mut c = Clip { id, name: format!("S{id}"), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 8, ..Default::default() };
        let s = schemas::clip_video();
        c.video.set(s, "zoom", [0.1, 0.1, 0.0, 0.0], None).unwrap();
        c
    };
    p.active_sequence = p.add_sequence(Sequence {
        id: 40,
        name: "T".into(),
        width: W as u32,
        height: H as u32,
        rate: FrameRate::new(25, 1),
        video: vec![
            Arc::new(Track { id: 5, clips: vec![Arc::new(square(51))], ..Default::default() }),
            Arc::new(Track { id: 6, clips: vec![Arc::new(square(52))], ..Default::default() }),
        ],
        audio: vec![Arc::new(Track { id: 7, kind: TrackKind::Audio, ..Default::default() })],
        ..Default::default()
    });
    p
}
impl Rig {
    fn new(name: &str) -> Rig {
        Rig::of(name, project())
    }
    fn of(name: &str, mut p: Project) -> Rig {
        let dir = std::env::temp_dir().join(format!("pn-formulas-{name}-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        p.path = dir.join("t.pounce").to_string_lossy().into_owned();
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        Rig { app: App::new(e), dir }
    }
    fn call(&self, tool: &str, a: Value) -> Result<Value> {
        self.app.call(&Ctx::none(), tool, a).map(|o| o.json)
    }
    #[track_caller]
    fn ok(&self, tool: &str, a: Value) -> Value {
        self.call(tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
    }
    #[track_caller]
    fn no(&self, tool: &str, a: Value) -> String {
        match self.call(tool, a.clone()) {
            Ok(o) => panic!("{tool} {a} should fail: {o}"),
            Err(e) => format!("{e:#}"),
        }
    }
    fn p(&self) -> ProjectRef {
        self.app.engine.doc.snapshot()
    }
    fn seq(&self) -> SequenceRef {
        self.p().active().unwrap().clone()
    }
    /// What a parameter makes at a moment, as it is drawn.
    #[track_caller]
    fn at(&self, param: &str, t: f64) -> f64 {
        self.vec(param, t)[0]
    }
    #[track_caller]
    fn vec(&self, param: &str, t: f64) -> Vec<f64> {
        let o = self.ok("param_get", json!({"target": param, "at": t}));
        let id = param.rsplit('.').next().unwrap();
        let _ = &o;
        let l = self.ok("link", json!({"op": "list", "target": param, "at": t}));
        let l = l["links"].as_array().unwrap().iter().find(|x| x["param"].as_str().unwrap().ends_with(&format!(".{id}"))).unwrap_or_else(|| panic!("{l}")).clone();
        assert!(l["problems"].is_null(), "{l}");
        match &l["now"] {
            Value::Array(v) => v.iter().map(|x| x.as_f64().unwrap()).collect(),
            x => vec![x.as_f64().unwrap_or_else(|| panic!("{l}"))],
        }
    }
    fn expr(&self, target: &str, param: &str, e: &str) -> Value {
        self.ok("keyframe", json!({"op": "expression", "target": target, "param": param, "expr": e}))
    }
    /// A sound file as a clip on a sound track.
    fn lay(&self, track: usize, start: f64, name: &str, x: &[f32]) -> Id {
        let f = self.dir.join(format!("{name}.wav"));
        pn_audio::offline::write_wav(&f, SR, 1, 32, x).unwrap();
        let known = self.p().media.values().find(|m| m.name.starts_with(name)).map(|m| m.id);
        let media = known.unwrap_or_else(|| {
            self.ok("media_import", json!({"paths": [f.to_string_lossy()]}));
            self.p().media.values().find(|m| m.name.starts_with(name)).unwrap().id
        });
        let t = self.seq().audio[track].id;
        self.app
            .engine
            .doc
            .edit("lay", "", |p| {
                let (id, sid) = (p.new_id(), p.active_sequence);
                p.track_mut(sid, t)?.clips.push(Arc::new(Clip { id, media, name: name.into(), start: Time::from_secs(start), dur: Time::from_scale(x.len() as i64, SR as i64), ..Default::default() }));
                Ok(id)
            })
            .unwrap()
    }
    /// How loud the mix is around a moment (RMS of both channels, 20 ms).
    fn loud(&self, t: f64) -> f64 {
        let p = self.p();
        let s = p.active().unwrap().clone();
        let from = ((t - 0.01) * SR as f64) as i64;
        let x = pn_audio::offline::render_range(&p, &s, SR, (from, from + SR as i64 / 50), &*self.app.engine.sound.assets, &pn_audio::RenderOpts::offline(), &mut |_| true).unwrap();
        (x.iter().map(|v| *v as f64 * *v as f64).sum::<f64>() / x.len().max(1) as f64).sqrt()
    }
    fn picture(&self, t: f64) -> Vec<[f32; 4]> {
        let o = pn_render::RenderOpts { exact: true, ..pn_render::RenderOpts::new(W as u32, H as u32) };
        self.app.engine.render_frame(&self.seq(), Time::from_secs(t), &o).unwrap().px
    }
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// The first number of a value.
fn one_of(v: &expr::Val) -> f64 {
    match v {
        expr::Val::Num(x, _) => x[0],
        v => panic!("{v:?}"),
    }
}
fn tone(secs: f64, amp: impl Fn(f64) -> f64) -> Vec<f32> {
    tone_of(997.0, secs, amp)
}
fn tone_of(hz: f64, secs: f64, amp: impl Fn(f64) -> f64) -> Vec<f32> {
    (0..(secs * SR as f64) as usize)
        .map(|i| {
            let t = i as f64 / SR as f64;
            (amp(t) * 2f64.sqrt() * (t * hz * std::f64::consts::TAU).sin()) as f32
        })
        .collect()
}
fn close(a: f64, b: f64, tol: f64) -> bool {
    (a - b).abs() <= tol
}

// ------------------------------------------------------------------ key-expressions
/// A formula is set, read, changed as text and taken away; each is one step; what is wrong is refused and nothing changes.
#[test]
fn expressions_are_set_read_and_taken_away() {
    let r = Rig::new("set");
    r.ok("param_set", json!({"target": "clip:51", "values": {"opacity": 40}}));
    let o = r.expr("clip:51", "opacity", "value + 10 * time");
    assert_eq!(o["value"], json!(40.0), "{o}");
    for t in [0.0, 1.0, 3.2] {
        assert!(close(r.at("clip:51.opacity", t), 40.0 + 10.0 * t, 1e-9));
    }
    let o = r.ok("keyframe", json!({"op": "expression", "target": "clip:51.opacity", "at": 2}));
    assert_eq!((&o["expression"], &o["base"], &o["modifiers"], &o["value"]), (&json!("value + 10 * time"), &json!("value + 10 * time"), &json!([]), &json!(60.0)), "{o}");
    // what would be made, without making it
    let before = r.p();
    let o = r.ok("keyframe", json!({"op": "expression", "target": "clip:51", "param": "opacity", "expr": "25", "check": true}));
    assert_eq!((&o["value"], *r.p() == *before), (&json!(25.0), true));
    // wrong: said why, and everything as it was
    for (e, says) in [
        ("value +", "too early"),
        ("wobble(3)", "unknown function 'wobble'"),
        ("1 / (time - time)", "not a number"),
        ("@clip:99.opacity", "is not there"),
        ("@clip:51.opacitty", "no parameter 'opacitty'"),
        ("vec(1, 2, 3)", "1 numbers are needed, not 3"),
        ("\"a\"", "a number is needed, not a text"),
        ("@A9.level", "A9"),
        ("now()", "unknown function 'now'"),
    ] {
        let e = r.no("keyframe", json!({"op": "expression", "target": "clip:51", "param": "opacity", "expr": e}));
        assert!(e.contains(says), "{e}");
        assert!(*r.p() == *before, "{e}");
    }
    // text in the place of text, one step back
    r.expr("clip:51", "opacity", "90 - value");
    assert_eq!(r.at("clip:51.opacity", 1.0), 50.0);
    r.ok("history", json!({"op": "undo"}));
    assert!(*r.p() == *before);
    let o = r.ok("keyframe", json!({"op": "expression", "target": "clip:51", "param": "opacity", "remove": true}));
    assert!(o["diff"].to_string().contains("opacity"), "{o}");
    let c = r.seq().clip(51).unwrap().clone();
    assert!(c.video.link("opacity").is_none() && c.video.float(schemas::clip_video(), "opacity", Time::ZERO) == 40.0, "its own value is there again");
    let e = r.no("keyframe", json!({"op": "expression", "target": "clip:51", "param": "opacity", "remove": true}));
    assert!(e.contains("no expression"), "{e}");
    r.ok("history", json!({"op": "undo"}));
    assert!(*r.p() == *before);
    // keyframes go on under a formula
    r.ok("keyframe", json!({"op": "expression", "target": "clip:51", "param": "opacity", "remove": true}));
    for (t, v) in [(0, 0), (4, 80)] {
        r.ok("keyframe", json!({"op": "add", "target": "clip:51", "param": "opacity", "at": t, "value": v, "interp": "linear"}));
    }
    r.expr("clip:51", "opacity", "value / 2 + at(value, time - 1)");
    assert!(close(r.at("clip:51.opacity", 3.0), 30.0 + 40.0, 1e-4), "{}", r.at("clip:51.opacity", 3.0));
    // sound, transitions, jobs have none
    let e = r.no("keyframe", json!({"op": "expression", "target": "track:A1", "param": "volume", "expr": "1"}));
    assert!(e.contains("no links"), "{e}");
}
/// What goes in a circle is refused with all of its names, however it is set and however long it is; also by modifiers and at other times.
#[test]
fn circles_are_refused_by_name() {
    let r = Rig::new("circles");
    r.expr("clip:51", "opacity", "@clip:52.opacity / 2");
    r.expr("clip:52", "opacity", "@clip:52.rotation + 50");
    let before = r.p();
    for (target, param, e, names) in [
        ("clip:52", "rotation", "@clip:51.opacity", vec!["clip:52.rotation", "clip:51.opacity", "clip:52.opacity"]),
        ("clip:52", "rotation", "value | follow(@clip:51.opacity, delay: 1)", vec!["clip:52.rotation", "clip:51.opacity", "clip:52.opacity"]),
        ("clip:52", "rotation", "at(@clip:52.rotation, time - 1)", vec!["clip:52.rotation"]),
        ("clip:52", "rotation", "value | shake(amount: @clip:52.opacity)", vec!["clip:52.rotation", "clip:52.opacity"]),
    ] {
        for (tool, a) in [
            ("keyframe", json!({"op": "expression", "target": target, "param": param, "expr": e})),
            ("link", json!({"op": "set", "target": format!("{target}.{param}"), "expression": e})),
            ("param_set", json!({"target": target, "values": {param: {"link": e}}})),
        ] {
            let said = r.no(tool, a);
            assert!(said.contains("circle") && names.iter().all(|n| said.contains(n)), "{tool}: {said}");
            assert!(*r.p() == *before);
        }
    }
    let e = r.no("keyframe", json!({"op": "modifier", "target": "clip:52", "param": "rotation", "type": "follow", "params": {"source": "clip:51.opacity"}}));
    assert!(e.contains("circle"), "{e}");
}
/// Work and depth have limits: what goes beyond is said, the own value is drawn, and nothing takes long.
#[test]
fn limits_hold() {
    let mut p = project();
    // a row of effects, each of which reads the one before it many times (whoever writes such a file)
    let n = 30;
    let mut c = p.seq(40).unwrap().clip(51).unwrap().as_ref().clone();
    for i in 0..n {
        let mut f = Effect::new(100 + i, "gaussian_blur");
        let s = schemas::video_fx("gaussian_blur").unwrap();
        let before = if i == 0 { "time".to_string() } else { format!("@fx:{}.radius", 99 + i) };
        let many = (0..40).map(|k| format!("at({before}, time + {k})")).collect::<Vec<_>>().join(" + ");
        f.params.set_f(s, "radius", 3.0).unwrap();
        f.params.set_link(s, "radius", &format!("({many}) / 40")).unwrap();
        c.fx.push(f)
    }
    *p.clip_mut(40, 51).unwrap() = c;
    assert_eq!(validate::validate(&p), Vec::<String>::new());
    let r = Rig::of("limits", p);
    let t = std::time::Instant::now();
    let l = r.ok("link", json!({"op": "list", "target": format!("fx:{}", 99 + n), "at": 1}));
    let said = l.to_string();
    assert!(said.contains("more than 4096 parameters") || said.contains("more than 100000 operations"), "{said}");
    r.picture(1.0);
    // its own value is drawn, and what was in the middle of it when it ended is not what it is by itself
    let (p, s) = (r.p(), r.seq());
    let one = links::Eval::new(&p, &s);
    let of = |e: &links::Eval, i: Id, at: Time| one_of(&e.value(links::Owner::Fx(i), "radius", at).unwrap());
    assert_eq!(of(&one, 99 + n, Time::SECOND), 3.0);
    assert!(t.elapsed().as_secs_f64() < 20.0, "{:?}", t.elapsed());
    let mut alone = 0;
    for (i, k) in (103..106).flat_map(|i| (1..41).map(move |k| (i, k))) {
        let (after, fresh) = (links::Eval::new(&p, &s), links::Eval::new(&p, &s));
        of(&after, 99 + n, Time::SECOND);
        let want = of(&fresh, i, Time::SECOND * k);
        if fresh.problems().is_empty() {
            alone += 1;
            assert_eq!(of(&after, i, Time::SECOND * k), want, "fx:{i} at {k}");
        }
    }
    assert!(alone >= 40, "{alone} can be made by themselves");
    // references that follow each other for ever
    let long = (0..40).fold("1".to_string(), |a, _| format!("({a} + time)"));
    r.expr("clip:52", "opacity", &long);
    assert!(close(r.at("clip:52.opacity", 1.0), 41.0, 1e-9));
    let e = r.no("keyframe", json!({"op": "expression", "target": "clip:52", "param": "opacity", "expr": "1 + ".repeat(2000) + "1"}));
    assert!(e.contains("characters"), "{e}");
}
/// What is heard: the level of a clip, a track and the timeline is that of the mix, with volumes, fades, keyframes, trims, speed and mutes, as soon as they are changed.
#[test]
fn levels_are_those_of_the_mix() {
    let r = Rig::new("levels");
    // 4 s: steps of 0.5 s each
    let x = tone(4.0, |t| [0.5, 0.05, 0.25, 0.0, 0.5, 0.1, 0.35, 0.02][(t * 2.0) as usize % 8]);
    let a = r.lay(0, 1.0, "steps", &x);
    let o = r.expr("clip:51", "opacity", "100 * @A1.level");
    assert_eq!(o["measured"][0]["seconds"], json!(4.0), "{o}");
    let text = r.seq().clip(51).unwrap().video.link("opacity").unwrap().text.to_string();
    assert_eq!(text, "100 * @track:7.level", "by its number");
    r.expr("clip:52", "opacity", &format!("100 * @clip:{a}.level"));
    r.expr("clip:52", "rotation", "100 * @timeline.level");
    // (the mix has two channels of a mono sound: 3 dB lower each by the pan law, or as it is)
    let k = r.loud(1.25) / (r.at("clip:52.rotation", 1.25) / 100.0).max(1e-9);
    assert!(close(k, 1.0, 0.02) || close(k, 0.5f64.sqrt(), 0.02), "{k}");
    let same = |r: &Rig, what: &str, faders: bool| {
        // (away from the edges of the steps, where a fiftieth says something of both)
        let mut seen = 0;
        for i in 0..32 {
            let t = 0.125 + i as f64 * 0.25 - 0.1;
            let (m, l) = (r.loud(t), r.at("clip:52.rotation", t) / 100.0);
            assert!(close(l * k, m, 0.012 * m.max(0.02) + 0.0006), "{what} at {t}: {} mixed {m}", l * k);
            seen += (m > 0.004) as u32;
            if !faders {
                assert!(close(r.at("clip:51.opacity", t), l * 100.0, 1e-6) && close(r.at("clip:52.opacity", t), l * 100.0, 1e-6), "{what} at {t}")
            }
        }
        assert!(seen > 4, "{what}: {seen}");
    };
    same(&r, "as it lies", false);
    // everything that is in the sound is in the level, at once and without measuring again
    let audio = |v: Value| {
        r.ok("param_set", json!({"target": format!("clip:{a}"), "values": v}));
    };
    audio(json!({"volume": -9}));
    same(&r, "quieter", false);
    let begin = r.p();
    let edit = |f: &dyn Fn(&mut Clip)| r.app.engine.doc.edit("edit", "", |p| Ok(f(p.clip_mut(40, a)?))).unwrap();
    edit(&|c| (c.src_in, c.dur) = (Time::from_secs(0.5), Time::from_secs(3.5)));
    same(&r, "trimmed", false);
    edit(&|c| (c.speed, c.preserve_pitch, c.dur) = (2.0, false, Time::from_secs(1.75)));
    same(&r, "twice as fast", false);
    r.app.engine.doc.edit("as it was", "", |p| Ok(*p = (*begin).clone())).unwrap();
    r.ok("edit", json!({"op": "move", "clips": [format!("clip:{a}")], "dt": "12f"}));
    same(&r, "moved", false);
    audio(json!({"fade_in": 1.5, "fade_out": 1.0}));
    same(&r, "faded", false);
    audio(json!({"volume": {"keys": [{"t": 0, "v": -20}, {"t": 4, "v": 3}]}}));
    same(&r, "a line of volume", false);
    r.ok("param_set", json!({"target": "track:A1", "values": {"volume": -6}}));
    assert!(close(r.at("clip:51.opacity", 3.8), r.at("clip:52.rotation", 3.8), 1e-6));
    same(&r, "the fader of the track", true);
    r.ok("param_set", json!({"target": "master", "values": {"volume": -4}}));
    same(&r, "the master", true);
    // two at once; muted
    r.ok("track", json!({"op": "add", "kind": "audio"}));
    r.lay(1, 0.0, "second", &tone_of(1503.0, 6.0, |t| if t < 3.0 { 0.2 } else { 0.0 }));
    let e = r.ok("link", json!({"op": "list", "target": "clip:52.rotation", "at": 1.0})).to_string();
    assert!(e.contains("not measured"), "what came later is said: {e}");
    let o = r.ok("keyframe", json!({"op": "measure"}));
    assert_eq!(o["measured"].as_array().unwrap().len(), 1, "{o}");
    let (one, two) = (r.at("clip:51.opacity", 3.8), r.at("clip:52.rotation", 3.8));
    assert!(one > 1.0 && two > 1.0);
    let m = r.loud(2.4);
    let l = r.at("clip:52.rotation", 2.4) / 100.0;
    assert!(close(l, m, 0.02 * m) || close(l * 0.5f64.sqrt(), m, 0.02 * m), "{l} {m}");
    r.ok("track", json!({"op": "set", "track": "A1", "values": {"muted": true}}));
    assert_eq!(r.at("clip:51.opacity", 3.8), 0.0);
    assert!(r.ok("keyframe", json!({"op": "measure", "target": "timeline"}))["measured"].as_array().unwrap().is_empty());
    // of one's own clip: the sound that belongs to it
    r.ok("track", json!({"op": "set", "track": "A1", "values": {"muted": false}}));
    let e = r.no("keyframe", json!({"op": "expression", "target": "clip:51", "param": "rotation", "expr": "@clip.level"}));
    assert!(e.contains("has no sound"), "{e}");
    r.app.engine.doc.edit("tie", "", |p| {
        let sid = p.active_sequence;
        p.clip_mut(sid, 51)?.link = 900;
        p.clip_mut(sid, a)?.link = 900;
        Ok(())
    }).unwrap();
    r.expr("clip:51", "rotation", "100 * @clip.level");
    assert!(close(r.at("clip:51.rotation", 3.8) , r.at("clip:52.opacity", 3.8), 1e-9));
    // a timeline in a clip: what is heard in it, at its moment
    r.ok("param_set", json!({"target": "clip:51", "values": {"opacity": 100}}));
}
/// A recording that is cut to what is used (an archive) takes the levels of that part along.
#[test]
fn a_part_of_a_recording_keeps_its_levels() {
    let r = Rig::new("part");
    let a = r.lay(0, 0.0, "steps", &tone(6.0, |t| 0.1 * (1.0 + t.floor())));
    r.app.engine.doc.edit("trim", "", |p| {
        let c = p.clip_mut(40, a)?;
        (c.src_in, c.dur) = (Time::SECOND * 2, Time::SECOND * 3);
        Ok(())
    }).unwrap();
    r.expr("clip:51", "opacity", "100 * @A1.level");
    let at = |r: &Rig| [0.5, 1.5, 2.5, 3.5].map(|t| (r.at("clip:51.opacity", t) * 1e6).round());
    let before = at(&r);
    assert!(before[0] > 25e6 && before[1] > before[0] && before[3] == 0.0, "{before:?}");
    let m = r.seq().clip(a).unwrap().media;
    r.app.engine.doc.edit("archive", "", |p| Ok(pn_engine::carry::package::shift(p, m, &pn_engine::carry::package::Cut { from: Time::SECOND * 2, to: Time::SECOND * 5 }))).unwrap();
    assert_eq!((at(&r), r.p().media[&m].measured[0].levels.len()), (before, 150));
}
/// A compound clip is heard as the timeline in it.
#[test]
fn nested_sound_is_heard() {
    let r = Rig::new("nested");
    let a = r.lay(0, 0.0, "steps", &tone(4.0, |t| if t < 2.0 { 0.4 } else { 0.1 }));
    r.expr("clip:51", "opacity", "100 * @A1.level");
    let was: Vec<f64> = [0.5, 1.5, 2.5, 3.5].iter().map(|t| r.at("clip:51.opacity", *t)).collect();
    r.ok("compound", json!({"op": "create", "clips": [format!("clip:{a}")], "name": "Inside"}));
    let now: Vec<f64> = [0.5, 1.5, 2.5, 3.5].iter().map(|t| r.at("clip:51.opacity", *t)).collect();
    assert!(r.seq().audio[0].clips[0].is_nested() && was.iter().zip(&now).all(|(a, b)| close(*a, *b, 1e-6)) && was[0] > 30.0 && was[3] < 15.0, "{was:?} {now:?}");
}
/// The beats of a song, as it lies in the timeline.
#[test]
fn beats_are_those_of_the_song() {
    let r = Rig::new("beats");
    let bpm = 120.0;
    let mut x = vec![0.0f32; SR as usize * 16];
    for k in 0..32 {
        let i = (k as f64 * 60.0 / bpm * SR as f64) as usize;
        for j in 0..9000.min(x.len() - i) {
            let u = j as f64 / SR as f64;
            x[i + j] += ((std::f64::consts::TAU * 55.0 * u).sin() * (-u * 16.0).exp()) as f32 * if k % 4 == 0 { 0.8 } else { 0.4 }
        }
    }
    let c = r.lay(0, 1.0, "song", &x);
    r.expr("clip:51", "opacity", "@A1.beat * 100");
    r.expr("clip:52", "opacity", "@A1.bar");
    r.expr("clip:52", "rotation", "@A1.beats");
    // (a beat is found within 20 ms)
    for i in 0..24 {
        let t = 1.3 + i as f64 * 0.25;
        let want = (t - 1.0) % 0.5;
        assert!(close(r.at("clip:51.opacity", t) / 100.0, want, 0.021), "{t}: {} want {want}", r.at("clip:51.opacity", t));
    }
    let bars: Vec<f64> = (0..8).map(|k| r.at("clip:52.opacity", 1.1 + k as f64 * 0.5)).collect();
    assert_eq!(bars, [1.0, 2.0, 3.0, 4.0, 1.0, 2.0, 3.0, 4.0]);
    assert_eq!(r.at("clip:52.rotation", 1.1) + 6.0, r.at("clip:52.rotation", 4.1));
    // twice as fast: beats twice as often
    r.ok("param_set", json!({"target": format!("clip:{c}"), "values": {"speed": 2}}));
    let x = r.at("clip:51.opacity", 1.3) / 100.0;
    assert!(close(x, 0.3 % 0.25, 0.02), "{x}");
    // a pulse of the picture: on every beat it is there, and fades
    r.ok("keyframe", json!({"op": "modifier", "target": "clip:52", "param": "rotation", "type": "beat", "params": {"source": "A1", "amount": 30, "release": 0.1, "every": 2}}));
}

// ------------------------------------------------------------------ key-modifiers
/// Modifiers are put on, changed, taken away, one step each, as parts of one text; their kinds are told with their arguments.
#[test]
fn modifiers_are_parts_of_one_text() {
    let r = Rig::new("mods");
    let kinds = r.ok("keyframe", json!({"op": "modifier"}))["kinds"].clone();
    let ids: Vec<&str> = kinds.as_array().unwrap().iter().map(|k| k["type"].as_str().unwrap()).collect();
    assert_eq!(ids, ["shake", "perturb", "random", "follow", "stretch", "audio", "beat", "midi"]);
    let text = |r: &Rig| r.seq().clip(51).unwrap().video.link("position").map(|e| e.text.to_string());
    let m = |v: Value| {
        let mut a = json!({"op": "modifier", "target": "clip:51", "param": "position"});
        v.as_object().unwrap().iter().for_each(|(k, x)| a[k] = x.clone());
        a
    };
    let o = r.ok("keyframe", m(json!({"type": "shake", "params": {"amount": [6, 2], "seed": 3}})));
    assert_eq!((text(&r).unwrap().as_str(), &o["index"]), ("value | shake(amount: vec(6, 2), seed: 3)", &json!(0)), "{o}");
    let one = r.p();
    r.ok("keyframe", m(json!({"type": "stretch", "params": {"speed": 2}})));
    r.ok("keyframe", m(json!({"type": "random", "index": 0, "params": {"every": 0.25}})));
    assert_eq!(text(&r).unwrap(), "value | random(every: 0.25) | shake(amount: vec(6, 2), seed: 3) | stretch(speed: 2)");
    r.ok("keyframe", m(json!({"index": 1, "params": {"amount": "@clip:52.opacity / 10", "seed": null}})));
    assert_eq!(text(&r).unwrap(), "value | random(every: 0.25) | shake(amount: @clip:52.opacity / 10) | stretch(speed: 2)");
    // one of its arguments: the others stay; one in the middle is taken away
    let o = r.ok("keyframe", m(json!({"index": 0, "params": {"amount": 4}, "check": true})));
    assert_eq!(o["expression"], "value | random(amount: 4, every: 0.25) | shake(amount: @clip:52.opacity / 10) | stretch(speed: 2)", "{o}");
    r.ok("keyframe", m(json!({"index": 1, "remove": true})));
    assert_eq!(text(&r).unwrap(), "value | random(every: 0.25) | stretch(speed: 2)");
    r.ok("history", json!({"op": "undo"}));
    let o = r.ok("keyframe", m(json!({})));
    assert_eq!(o["modifiers"][1], json!({"index": 1, "type": "shake", "params": {"amount": "@clip:52.opacity / 10"}}), "{o}");
    let before = r.p();
    for (v, says) in [
        (json!({"type": "wobble"}), "wobble"),
        (json!({"type": "shake", "params": {"speeed": 1}}), "has no 'speeed'"),
        (json!({"type": "shake", "params": {"speed": -1}}), "speed is 0 to 1000"),
        (json!({"type": "follow"}), "source is needed"),
        (json!({"type": "midi"}), "source is needed"),
        (json!({"type": "shake", "file": "/x.mid"}), "file is of midi"),
        (json!({"type": "follow", "params": {"source": "A1"}}), "expected '.parameter'"),
        (json!({"type": "audio", "params": {"source": "clip:51.opacity"}}), "no parameter is expected"),
        (json!({"index": 7, "params": {}}), "modifiers 0 to 2"),
        (json!({"remove": true}), "index says"),
        (json!({"type": "shake", "params": 5}), "params"),
        (json!({"type": "shake", "params": {"amount": true}}), "cannot be true"),
    ] {
        let e = r.no("keyframe", m(v.clone()));
        assert!(e.contains(says) && *r.p() == *before, "{v}: {e}");
    }
    for _ in 0..3 {
        r.ok("keyframe", m(json!({"index": 0, "remove": true})));
    }
    assert_eq!(text(&r), None, "no modifier and no formula: nothing is left of it");
    for _ in 0..5 {
        r.ok("history", json!({"op": "undo"}));
    }
    assert!(*r.p() != *one);
    r.ok("history", json!({"op": "undo"}));
    assert!(*r.p() == *one, "each was one step");
    // behind a formula
    r.expr("clip:51", "opacity", "@clip:52.opacity / 2");
    r.ok("keyframe", json!({"op": "modifier", "target": "clip:51", "param": "opacity", "type": "perturb"}));
    assert_eq!(r.seq().clip(51).unwrap().video.link("opacity").unwrap().text.to_string(), "@clip:52.opacity / 2 | perturb()");
}
/// Seeds, not chance: these numbers are those of the first day, on every Mac and in every run.
#[test]
fn seeded_numbers_stay() {
    let r = Rig::new("seeds");
    let mut seen = vec![];
    for e in ["0 | shake(100, 4, seed: 3)", "0 | shake(100, 4, 0, 3)", "0 | perturb(100, 2, 3, 5)", "0 | random(100, 0.5, 9)", "100 * noise(time * 3, 4)", "100 * random(time * 2, 4)"] {
        r.expr("clip:51", "rotation", e);
        let v: Vec<f64> = [0.0, 0.31, 1.0, 2.77, 7.96].iter().map(|t| (r.at("clip:51.rotation", *t) * 1e6).round() / 1e6).collect();
        seen.push((e, v))
    }
    let stored = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored/seeds.json")).unwrap_or_default();
    let now = serde_json::to_string_pretty(&seen).unwrap();
    if std::env::var("POUNCE_STORE").is_ok() {
        std::fs::write(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored/seeds.json"), &now).unwrap();
    }
    assert_eq!(stored.trim(), now.trim());
    for (i, (e, a)) in seen.iter().enumerate() {
        assert!(a.iter().any(|x| *x != a[0]) && a.iter().all(|x| x.abs() <= 100.0), "{e}");
        assert!(seen[..i].iter().all(|o| o.1 != *a), "{e}");
    }
}
/// Whoever draws a frame, in whatever order, from the file again or beside other frames: the same picture.
#[test]
fn every_render_is_the_same() {
    let r = Rig::new("same");
    r.lay(0, 0.0, "steps", &tone(8.0, |t| 0.5 * (t * 3.0).sin().abs()));
    r.expr("clip:51", "position", "value + vec(40 * sin(time * 2), 0) | shake(vec(12, 30), 6, seed: 8)");
    r.expr("clip:52", "position", "value | follow(@clip:51.position, delay: 0.4, smooth: 0.3) | audio(@A1, amount: vec(0, 25))");
    r.expr("clip:52", "rotation", "value | perturb(25, 3) | beat(bpm: 100, amount: 20)");
    let times: Vec<f64> = (0..20).map(|i| i as f64 * 0.36).collect();
    let first: Vec<Vec<[f32; 4]>> = times.iter().map(|t| r.picture(*t)).collect();
    assert!(first.windows(2).filter(|w| w[0] != w[1]).count() > 15, "it moves");
    let back: Vec<Vec<[f32; 4]>> = times.iter().rev().map(|t| r.picture(*t)).collect();
    assert!(first.iter().eq(back.iter().rev()), "backwards");
    // another program, from the file
    r.ok("project", json!({"op": "save"}));
    let f = r.dir.join("t.pounce");
    let o = Rig::new("same-2");
    o.ok("project", json!({"op": "open", "path": f.to_string_lossy()}));
    for (i, t) in times.iter().enumerate().rev() {
        assert!(o.picture(*t) == first[i], "from the file at {t}");
    }
    let p = r.p();
    let q: Project = serde_json::from_str(&serde_json::to_string(&*p).unwrap()).unwrap();
    assert!(q.media.values().all(|m| !m.measured.is_empty()) && q.seq(40).unwrap().clip(52).unwrap().video == p.seq(40).unwrap().clip(52).unwrap().video);
}
/// A modifier in the picture: the square is where the formula says, in whole frames of motion.
#[test]
fn the_picture_is_where_the_formula_says() {
    let r = Rig::new("place");
    r.ok("edit", json!({"op": "disable", "clips": ["clip:52"]}));
    r.expr("clip:51", "position", "vec(10 + 20 * time, 0) | stretch(2)");
    let middle = |px: &[[f32; 4]]| {
        let row = &px[W * (H / 2)..W * (H / 2 + 1)];
        let on: Vec<usize> = row.iter().enumerate().filter(|x| x.1[0] > 0.5).map(|x| x.0).collect();
        (on[0] + on[on.len() - 1] + 1) as f64 / 2.0
    };
    for t in [0.0, 0.4, 1.0, 1.6] {
        let m = middle(&r.picture(t)) - W as f64 / 2.0;
        assert!(close(m, 10.0 + 40.0 * t, 1.0), "{t}: {m}");
    }
}
/// A MIDI file drives a parameter: the velocity of its notes, of one note, a controller; it is in the project, and gone with the last one that plays it.
#[test]
fn a_midi_file_plays() {
    let r = Rig::new("midi");
    let ev: &[u8] = &[0, 0x90, 60, 127, 0x83, 0x60, 0x80, 60, 0, 0, 0x90, 64, 64, 0x83, 0x60, 0x80, 64, 0, 0, 0xb0, 7, 127, 0, 0xff, 0x2f, 0];
    let mut f = b"MThd\0\0\0\x06\0\0\0\x01\x01\xe0MTrk".to_vec();
    f.extend((ev.len() as u32).to_be_bytes());
    f.extend(ev);
    let path = r.dir.join("Beat one.mid");
    std::fs::write(&path, &f).unwrap();
    let m = |p: &str, params: Value| r.ok("keyframe", json!({"op": "modifier", "target": "clip:51", "param": p, "type": "midi", "file": path.to_string_lossy(), "params": params}));
    r.ok("param_set", json!({"target": "clip:51", "values": {"opacity": 10}}));
    let before = r.p();
    m("opacity", json!({"amount": 50, "release": 0.25}));
    assert_eq!((r.p().scores.len(), r.p().scores[0].name.as_str(), r.p().scores[0].notes.len()), (1, "Beat one", 2));
    r.ok("history", json!({"op": "undo"}));
    assert!(*r.p() == *before, "the file and the formula are one step");
    r.ok("history", json!({"op": "redo"}));
    m("rotation", json!({"amount": 50, "note": 64, "at": 1}));
    assert_eq!(r.p().scores.len(), 1, "one file is kept once");
    m("zoom", json!({"amount": 2, "controller": 7}));
    for (t, want) in [(0.2, 60.0), (0.7, 10.0 + 50.0 * 64.0 / 127.0), (1.5, 10.0 + 50.0 * 64.0 / 127.0 * (-2.0f64).exp())] {
        assert!(close(r.at("clip:51.opacity", t), want, 1e-4), "{t}: {}", r.at("clip:51.opacity", t));
    }
    for (t, want) in [(0.7, 0.0), (1.2, 0.0), (1.6, 50.0 * 64.0 / 127.0)] {
        assert!(close(r.at("clip:51.rotation", t), want, 1e-4), "{t}");
    }
    for (t, want) in [(0.9, 0.1), (1.1, 2.1)] {
        assert!(r.vec("clip:51.zoom", t).iter().all(|x| close(*x, want, 1e-6)), "{t}: {:?}", r.vec("clip:51.zoom", t));
    }
    // of one channel (counted from 1) or of any
    let id = r.p().scores[0].id;
    for (channel, want) in [(0, 2.1), (1, 2.1), (2, 0.1)] {
        let e = format!("value | midi(@midi:{id}, amount: 2, controller: 7, channel: {channel})");
        let o = r.ok("keyframe", json!({"op": "expression", "target": "clip:51", "param": "zoom", "expr": e, "check": true, "at": 1.1}));
        assert!(close(o["value"][0].as_f64().unwrap_or(-1.0), want, 1e-5), "{channel}: {o}");
    }
    // in another project with numbers of its own
    let mut q = project();
    let t = merge::absorb(&mut q, (*r.p()).clone(), "other").timelines[0];
    let e = q.seq(t).unwrap().video[0].clips[0].video.link("opacity").unwrap().text.to_string();
    assert!(q.scores.len() == 1 && e.contains(&format!("@midi:{}", q.scores[0].id)) && q.scores[0].id != r.p().scores[0].id, "{e}");
    assert_eq!(validate::validate(&q), Vec::<String>::new());
    // what is no MIDI file is refused
    std::fs::write(r.dir.join("no.mid"), b"nothing").unwrap();
    let e = r.no("keyframe", json!({"op": "modifier", "target": "clip:52", "param": "opacity", "type": "midi", "file": r.dir.join("no.mid").to_string_lossy()}));
    assert!(e.contains("Standard MIDI File"), "{e}");
    for p in ["opacity", "rotation"] {
        r.ok("keyframe", json!({"op": "modifier", "target": "clip:51", "param": p, "index": 0, "remove": true}));
    }
    assert_eq!(r.p().scores.len(), 1);
    r.ok("keyframe", json!({"op": "expression", "target": "clip:51", "param": "zoom", "remove": true}));
    assert!(r.p().scores.is_empty());
}
/// A copy of a timeline listens to its own tracks; what changes what is heard changes the pictures that follow it, and no others.
#[test]
fn copies_and_changes() {
    let r = Rig::new("copies");
    let a = r.lay(0, 0.0, "steps", &tone(4.0, |_| 0.4));
    r.expr("clip:51", "opacity", "100 * @A1.level | audio(@track:7)");
    let o = r.ok("timeline", json!({"op": "duplicate", "name": "Copy"}));
    let _ = o;
    let p = r.p();
    let copy = p.sequences.values().find(|s| s.name == "Copy").unwrap();
    let e = copy.video[0].clips[0].video.link("opacity").unwrap().text.to_string();
    assert_eq!(e, format!("100 * @track:{0}.level | audio(@track:{0})", copy.audio[0].id));
    let of = |f: &dyn Fn(&mut Project)| {
        let mut q = (*p).clone();
        f(&mut q);
        q.timeline_changes(&p, 40).shown
    };
    assert_eq!(of(&|q| q.clip_mut(40, a).unwrap().audio.set_f(schemas::clip_audio(), "volume", -6.0).unwrap()), vec![51], "another volume");
    assert_eq!(of(&|q| q.track_mut(40, 7).unwrap().muted = true), vec![51]);
    let m = *p.media.keys().next().unwrap();
    assert!(of(&|q| Arc::make_mut(&mut q.media_mut(m).unwrap().measured[0]).levels[3] = 9).contains(&51));
    assert_eq!(of(&|q| q.name = "other".into()), Vec::<Id>::new());
    assert_eq!(of(&|q| q.seq_mut(40).unwrap().markers.push(Marker { id: 999, ..Default::default() })), Vec::<Id>::new());
    let c = p.seq(40).unwrap().clip(51).unwrap().clone();
    assert!(p.reach(40, &c).contains(&changes::Reach::Timeline(40)));
}
