//! edit-subframe-audio: sound is trimmed, rolled, slipped, moved, cut and faded to the sample when that is asked for, and is heard at that very sample;
//! pictures stay on frames; what lies between frames says so, and goes back onto them, its sound where it was.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: i64 = 48000;
/// Samples of a frame.
const FRAME: i64 = 1920;
struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
/// A file whose every sample says where it is (a ramp); A1: clips 120 (file 1..3 s at 1 s) and 121 (file 5..7 s at 3 s); A2: clip 122, linked to the
/// picture 130 on V1.
fn kit(name: &str) -> Kit {
    let d = std::env::temp_dir().join(format!("pn-subframe-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let f = d.join("in.wav");
    let x: Vec<f32> = (0..SR * 10).map(|i| 0.1 + i as f32 / (SR * 10) as f32 * 0.8).collect();
    pn_audio::offline::write_wav(&f, SR as u32, 1, 32, &x).unwrap();
    let dur = Time::SECOND * 10;
    let audio = vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: SR as u32, layout: "mono".into(), duration: dur, ..Default::default() }];
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    p.add_media(MediaItem { id: 7, name: "in.wav".into(), path: f.to_string_lossy().into(), info: MediaInfo { duration: dur, audio, ..Default::default() }, ..Default::default() });
    let s = Time::from_secs;
    let c = |id: Id, at: f64, from: f64, link: Id| Arc::new(Clip { id, link, name: format!("c{id}"), media: 7, start: s(at), dur: s(2.0), src_in: s(from), ..Default::default() });
    let v = Arc::new(Clip { id: 130, link: 9, kind: ClipKind::Generator, generator: "solid".into(), start: s(1.0), dur: s(2.0), ..Default::default() });
    let t = |id: Id, kind: TrackKind, clips: Vec<ClipRef>| Arc::new(Track { id, kind, clips, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence {
        name: "T".into(),
        rate: FrameRate::new(25, 1),
        video: vec![t(10, TrackKind::Video, vec![v])],
        audio: vec![t(20, TrackKind::Audio, vec![c(120, 1.0, 1.0, 0), c(121, 3.0, 5.0, 0)]), t(21, TrackKind::Audio, vec![c(122, 1.0, 1.0, 9)])],
        ..Default::default()
    });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Kit { app: App::new(e), d }
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    fn clip(&self, id: Id) -> ClipRef {
        self.app.project().active().unwrap().clip(id).unwrap_or_else(|| panic!("no clip:{id}")).clone()
    }
    /// Samples of the timeline.
    fn at(&self, id: Id) -> (f64, f64) {
        let c = self.clip(id);
        (c.start.secs() * SR as f64, c.end().secs() * SR as f64)
    }
    /// What is heard of one track: the sample of the file that is at each sample, None where there is nothing.
    fn heard(&self, track: usize) -> Vec<Option<f64>> {
        let mut p = Project::clone(&self.app.project());
        let mut q = Sequence::clone(p.active().unwrap());
        for (i, t) in q.audio.iter_mut().enumerate() {
            Arc::make_mut(t).muted = i != track;
        }
        let q = Arc::new(q);
        p.sequences.insert(q.id, q.clone());
        let mut x = vec![0f32; SR as usize * 7 * 2];
        pn_audio::OfflineMix::new(&Arc::new(p), &q, SR as u32, self.app.engine.sound.assets.clone()).render(0, &mut x).unwrap();
        x.iter().step_by(2).map(|v| (*v > 0.05).then(|| (*v as f64 - 0.1) / 0.8 * (SR * 10) as f64)).collect()
    }
}
fn secs(samples: i64) -> f64 {
    samples as f64 / SR as f64
}
#[track_caller]
fn near(a: f64, b: f64, what: &str) {
    // (what a sample of the ramp says is known to a thirtieth)
    assert!((a - b).abs() < 0.04, "{what}: {a} and {b}");
}
fn smp(n: i64) -> String {
    format!("{n}smp")
}
impl Kit {
    #[track_caller]
    fn nudge(&self, id: Id, how: &str, n: i64) -> Value {
        self.run("nudge", json!({"op": "sound", "clips": [format!("clip:{id}")], "by": smp(n), "how": how}))
    }
}
/// Edges to the sample: the clip ends there and is heard up to there, and what is heard of it stays where it was; pictures' trims stay on frames.
#[test]
fn trims_are_to_the_sample() {
    for n in [1i64, 37, 657, 1919, 5000] {
        let k = kit("trim");
        let o = k.nudge(121, "tail", -n);
        near(k.at(121).1, (5 * SR - n) as f64, &format!("tail {n} {o}"));
        near(k.at(121).0, (3 * SR) as f64, "the other edge stays");
        let last = k.heard(0).iter().rposition(Option::is_some).unwrap() as i64;
        // (the last milliseconds fall; what is heard ends within them)
        assert!((last - (5 * SR - n)).abs() < 130, "{n}: the last sample is {last}");
        k.nudge(121, "tail", n + 2000);
        near(k.at(121).1, (5 * SR + 2000) as f64, "longer again");
        let k = kit("trim2");
        k.nudge(120, "head", n);
        near(k.at(120).0, (SR + n) as f64, "head");
        let h = k.heard(0);
        for i in [SR + n + 4000, SR + 40000] {
            near(h[i as usize].unwrap(), i as f64, "in step");
        }
        k.nudge(120, "head", -n - 777);
        near(k.at(120).0, (SR - 777) as f64, "earlier");
        near(k.heard(0)[(SR + 400) as usize].unwrap(), (SR + 400) as f64, "in step");
    }
    // a speed: the edge moves by time, its media by as much as it plays
    let k = kit("speed");
    k.app.engine.doc.edit("e", "", |p| { let s = p.active_sequence; let c = p.clip_mut(s, 120)?; c.speed = 1.5; c.preserve_pitch = false; Ok(()) }).unwrap();
    let at = k.heard(0)[(2 * SR) as usize].unwrap();
    k.nudge(120, "head", 1001);
    assert!((k.heard(0)[(2 * SR) as usize].unwrap() - at).abs() < 0.2, "in step at one and a half times");
    // where there is no room, or no media, or nothing would be left, it stops and says so
    let k = kit("stop");
    let o = k.nudge(120, "tail", 5000);
    near(k.at(120).1, (3 * SR) as f64, "the next clip is there");
    assert!(o["clamped"] == true && o["stopped_by"].as_str().unwrap().contains("next clip"), "{o}");
    k.nudge(120, "head", 10 * SR);
    near(k.at(120).1 - k.at(120).0, FRAME as f64, "a frame is left");
    let k = kit("media");
    k.nudge(120, "head", -5 * SR);
    near(k.at(120).0, 0.0, "the file, or the timeline, begins there");
}
/// The cut between two clips rolls, the content of a clip slips, to the sample; where nothing ends, nothing rolls.
#[test]
fn cuts_roll_and_contents_slip() {
    for n in [333i64, -1001] {
        let k = kit("roll");
        k.nudge(121, "roll", n);
        near(k.at(120).1, (3 * SR + n) as f64, "the one ends");
        near(k.at(121).0, (3 * SR + n) as f64, "the other begins");
        let h = k.heard(0);
        near(h[(3 * SR + n - 2000) as usize].unwrap(), (3 * SR + n - 2000) as f64, "the one is in step");
        near(h[(3 * SR + n + 2000) as usize].unwrap(), (5 * SR + n + 2000) as f64, "the other too");
    }
    let k = kit("none");
    let e = k.call("nudge", json!({"op": "sound", "clips": ["clip:120"], "by": "5smp", "how": "roll"})).unwrap_err();
    assert!(e.contains("no cut to roll"), "{e}");
    let k = kit("slip");
    k.nudge(120, "slip", -501);
    near(k.at(120).0, SR as f64, "it stays");
    near(k.heard(0)[(SR + 10000) as usize].unwrap(), (SR + 10000 + 501) as f64, "its content is later by as much");
}
/// Moved by samples, what is heard lands at the sample that was asked for; moved back it is where it was.
#[test]
fn moves_are_to_the_sample() {
    for n in [1i64, 480, 1001, -5, -1919] {
        let k = kit("move");
        k.run("edit", json!({"op": "move", "clips": ["clip:121"], "dt": "1s"}));
        k.nudge(120, "move", n);
        near(k.at(120).0, (SR + n) as f64, "start");
        near(k.heard(0)[(SR + 20000) as usize].unwrap(), (SR + 20000 - n) as f64, &format!("{n}: what is heard"));
        k.nudge(120, "move", -n);
        near(k.at(120).0, SR as f64, "and back");
    }
}
/// Fades of sound have the length that was asked for, to the sample; those of pictures are frames.
#[test]
fn fades_are_to_the_sample() {
    let k = kit("fade");
    k.run("param_set", json!({"target": "clip:120", "values": {"fade_in": secs(1001), "fade_out": secs(777), "fade_in_curve": "linear", "fade_out_curve": "linear"}}));
    let c = k.clip(120);
    near(c.fade_in.secs() * SR as f64, 1001.0, "in");
    near(c.fade_out.secs() * SR as f64, 777.0, "out");
    // heard: half way through it, at half (the file is a ramp, known at every sample)
    let mut p = Project::clone(&k.app.project());
    let mut q = Sequence::clone(p.active().unwrap());
    Arc::make_mut(&mut q.audio[1]).muted = true;
    let q = Arc::new(q);
    p.sequences.insert(q.id, q.clone());
    let mut x = vec![0f32; SR as usize * 4 * 2];
    pn_audio::OfflineMix::new(&Arc::new(p), &q, SR as u32, k.app.engine.sound.assets.clone()).render(0, &mut x).unwrap();
    let full = |i: i64| 0.1 + i as f64 / (SR * 10) as f64 * 0.8;
    for (i, want) in [(SR + 250, 250.0 / 1001.0), (SR + 500, 500.0 / 1001.0), (SR + 1001, 1.0), (3 * SR - 777, 1.0), (3 * SR - 388, 388.0 / 777.0)] {
        let got = x[i as usize * 2] as f64 / full(i);
        assert!((got - want).abs() < 2e-3, "sample {i}: {got:.4}, not {want:.4}");
    }
    let o = k.run("fade", json!({"op": "set", "clips": ["clip:121"], "in": "333smp", "out": "5ms"}));
    near(k.clip(121).fade_in.secs() * SR as f64, 333.0, &format!("{o}"));
    near(k.clip(121).fade_out.secs() * SR as f64, 240.0, "out");
    assert_eq!((&o["clips"][0]["in_f"], &o["clips"][0]["in_smp"]), (&json!(0), &json!(333)), "{o}");
    let o = k.run("fade", json!({"op": "get", "clips": ["clip:121"]}));
    assert_eq!(&o["clips"][0]["out_smp"], &json!(240), "{o}");
    let e = k.call("fade", json!({"op": "set", "clips": ["clip:121"], "in": "a while"})).unwrap_err();
    assert!(e.contains("a while"), "{e}");
    k.run("param_set", json!({"target": "clip:130", "values": {"fade_in": secs(1001)}}));
    near(k.clip(130).fade_in.secs() * SR as f64, FRAME as f64, "a picture's is a frame");
}
/// A picture is cut and moved in whole frames; what is linked with it stays when its sound goes by less, and that they differ is said; a rehearsal does
/// nothing and says the same.
#[test]
fn pictures_stay_on_frames() {
    let k = kit("picture");
    let p = k.app.project();
    for (v, why) in [
        (json!({"op": "sound", "clips": ["clip:130"], "by": "37smp"}), "is not sound"),
        (json!({"op": "sound", "clips": ["clip:130"], "by": "37smp", "how": "tail"}), "is not sound"),
        (json!({"op": "frames", "clips": ["clip:130"]}), "is not sound"),
        (json!({"op": "clips", "clips": ["clip:130"], "by": "0.5f"}), "whole number of frames"),
        (json!({"op": "sound", "clips": ["clip:120"], "by": "37smp", "how": "trim"}), "head, tail or roll"),
        (json!({"op": "frames", "clips": ["clip:120"], "by": "1smp"}), "does not take by"),
    ] {
        let e = k.call("nudge", v.clone()).err().unwrap_or_else(|| panic!("{v} went through"));
        assert!(e.contains(why), "{v}: {e}");
        assert!(k.app.project() == p, "{v}");
    }
    k.nudge(122, "head", 37);
    near(k.at(122).0, (SR + 37) as f64, "the sound alone");
    near(k.at(130).0, SR as f64, "the picture stays");
    let before = k.app.project();
    let v = json!({"op": "sound", "clips": ["clip:120"], "by": "-5smp", "how": "tail", "dry_run": true});
    let a = k.run("nudge", v.clone());
    assert!(k.app.project() == before);
    let b = k.run("nudge", json!({"op": "sound", "clips": ["clip:120"], "by": "-5smp", "how": "tail"}));
    assert_eq!(a["diff"], b["diff"]);
}
/// What lies between frames says by how many samples, in lists and in the difference of a step; back on frames its edges are the nearest ones, and its
/// sound stays where it was to the sample.
#[test]
fn it_is_told_and_goes_back() {
    let k = kit("back");
    let list = |k: &Kit| k.run("timeline_get", json!({"clips": ["clip:120"]})).to_string();
    assert!(list(&k).contains("clip:120 [25..75)"), "{}", list(&k));
    k.nudge(121, "move", 1000);
    let o = k.nudge(120, "move", 657);
    assert!(o["diff"].to_string().contains("[25..75)→[25+657smp..75+657smp)"), "{o}");
    assert!(list(&k).contains("clip:120 [25+657smp..75+657smp)"), "{}", list(&k));
    let before = k.heard(0);
    let steps = k.app.engine.doc.position().0;
    let o = k.run("nudge", json!({"op": "frames", "clips": ["clip:120"]}));
    assert_eq!((k.app.engine.doc.position().0, o["changed"].clone()), (steps + 1, json!(["clip:120"])), "{o}");
    assert!(list(&k).contains("clip:120 [25..75)"), "{}", list(&k));
    let after = k.heard(0);
    for i in [SR + 5000, 2 * SR, 3 * SR - 5000] {
        near(after[i as usize].unwrap(), before[i as usize].unwrap(), "its sound stays where it was");
    }
    // what is on frames is not touched, and makes no step
    let steps = k.app.engine.doc.position().0;
    let o = k.run("nudge", json!({"op": "frames", "clips": ["clip:120"]}));
    assert_eq!((k.app.engine.doc.position().0, o["changed"].clone()), (steps, json!([])), "{o}");
    // a clip that cannot reach the nearest one goes to the other: the file has 100 samples before it
    let k = kit("back2");
    k.app.engine.doc.edit("e", "", |p| {
        let s = p.active_sequence;
        let c = p.clip_mut(s, 120)?;
        (c.src_in, c.start, c.dur) = (Time::from_scale(100, SR), Time::from_scale(SR + 657, SR), Time::from_secs(1.0));
        Ok(())
    }).unwrap();
    k.run("nudge", json!({"op": "frames", "clips": ["clip:120"]}));
    near(k.at(120).0, (SR + FRAME) as f64, "the next frame, where it has sound");
    near(k.at(120).1, (2 * SR) as f64, "end");
    // a cut between frames: both sides go to the same frame, in one call
    for n in [400i64, 1500, -400, -1500] {
        let k = kit("cut");
        k.nudge(121, "roll", n);
        k.run("nudge", json!({"op": "frames", "clips": ["clip:120", "clip:121"]}));
        let want = 3 * SR + (n as f64 / FRAME as f64).round() as i64 * FRAME;
        near(k.at(120).1, want as f64, &format!("{n}: the one ends"));
        near(k.at(121).0, want as f64, &format!("{n}: the other begins"));
    }
}
/// Keys that lie closer to each other than half a frame are each their own: moved, shaped, smoothed, taken away by their time, it is the nearest one.
#[test]
fn keys_closer_than_a_frame_are_each_their_own() {
    let k = kit("keys");
    let add = |t: f64, v: f64| { k.run("keyframe", json!({"op": "add", "target": "clip:120", "param": "volume", "at": t, "value": v})); };
    let all = |k: &Kit| k.clip(120).audio.keys("volume").unwrap().iter().map(|x| ((x.t.secs() * 1e4).round() / 1e4, x.v[0], x.interp)).collect::<Vec<_>>();
    for (t, v) in [(1.5, -3.0), (1.506, -9.0), (1.512, -12.0), (2.5, 0.0)] {
        add(t, v);
    }
    // (they count from the beginning of the clip, at 1 s)
    let l = Interp::Linear;
    assert_eq!(all(&k), [(0.5, -3.0, l), (0.506, -9.0, l), (0.512, -12.0, l), (1.5, 0.0, l)]);
    k.run("keyframe", json!({"op": "move", "target": "clip:120", "param": "volume", "at": 1.506, "to": 1.5084}));
    assert_eq!(all(&k), [(0.5, -3.0, l), (0.5084, -9.0, l), (0.512, -12.0, l), (1.5, 0.0, l)]);
    k.run("keyframe", json!({"op": "ease", "target": "clip:120", "param": "volume", "at": 1.512, "interp": "hold"}));
    assert_eq!(all(&k)[2].2, Interp::Hold);
    assert!(all(&k)[0].2 == l && all(&k)[1].2 == l, "{:?}", all(&k));
    k.run("keyframe", json!({"op": "add", "target": "clip:120", "param": "volume", "at": 1.5084, "value": -10.0, "interp": "hold"}));
    assert_eq!((all(&k)[1].1, all(&k)[1].2, all(&k)[0].2), (-10.0, Interp::Hold, l));
    k.run("keyframe", json!({"op": "remove", "target": "clip:120", "param": "volume", "at": 1.5084}));
    assert_eq!(all(&k).iter().map(|x| x.0).collect::<Vec<_>>(), [0.5, 0.512, 1.5]);
    k.run("keyframe", json!({"op": "smooth", "target": "clip:120", "param": "volume", "at": 1.512}));
    assert_eq!(all(&k)[2].2, l, "the others are not smoothed: {:?}", all(&k));
}
