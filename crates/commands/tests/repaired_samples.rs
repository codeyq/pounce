//! Samples that were repaired are of the recording: a clip of it sounds, to the bit, like the same clip of a file that has those samples, whatever is done to it.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: usize = 48000;
/// Where the samples are in the recording.
const AT: usize = 96_000;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
/// Every channel another noise, of `secs` seconds.
fn recording(channels: usize, secs: usize, seed: u32) -> Vec<f32> {
    let mut x = seed.wrapping_mul(0x9e37_79b9) | 1;
    (0..SR * secs * channels)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 - 0.5) * 0.4
        })
        .collect()
}
fn drawn() -> Vec<f32> {
    (0..40).map(|i| if i % 3 == 0 { 0.9 } else { -0.7 + i as f32 * 0.01 }).collect()
}
fn mended(x: &[f32], channels: usize, only: Option<usize>) -> Vec<f32> {
    let mut y = x.to_vec();
    for (i, v) in drawn().into_iter().enumerate() {
        for k in (0..channels).filter(|k| only.is_none_or(|o| o == *k)) {
            y[(AT + i) * channels + k] = v;
        }
    }
    y
}
/// Media 7 is the recording, 8 the same with the samples in the file, 9 another one; clip 30 on A1 plays 7 from the beginning on. V1 is 10.
fn rig(name: &str, channels: usize, only: Option<usize>, format: ChannelFormat) -> Rig {
    let dir = std::env::temp_dir().join(format!("pn-repaired-样-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    p.path = dir.join("样.pounce").to_string_lossy().into_owned();
    let x = recording(channels, 6, 3);
    for (k, v) in [x.clone(), mended(&x, channels, only), recording(channels, 6, 77)].iter().enumerate() {
        let f = dir.join(format!("{k}.wav"));
        pn_audio::offline::write_wav(&f, SR as u32, channels as u32, 32, v).unwrap();
        let a = vec![AudioStream { codec: "pcm".into(), channels: channels as u32, sample_rate: SR as u32, duration: Time::SECOND * 6, ..Default::default() }];
        p.add_media(MediaItem { id: 7 + k as u64, name: format!("{k}.wav"), path: f.to_string_lossy().into(), info: MediaInfo { duration: Time::SECOND * 6, audio: a, ..Default::default() }, ..Default::default() });
    }
    let c = Arc::new(Clip { id: 30, media: 7, name: "sound".into(), dur: Time::SECOND * 6, ..Default::default() });
    let mut t = Track { id: 20, kind: TrackKind::Audio, clips: vec![c], ..Default::default() };
    t.feed.format = format;
    let v = Arc::new(Track { id: 10, kind: TrackKind::Video, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), width: 1920, height: 1080, video: vec![v], audio: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    Rig { app: App::new(e), dir }
}
impl Rig {
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    #[track_caller]
    fn refused(&self, tool: &str, v: Value) -> String {
        self.call(tool, v.clone()).err().unwrap_or_else(|| panic!("{tool} {v} was done"))
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    fn clip(&self) -> Arc<Clip> {
        self.seq().clip(30).unwrap().clone()
    }
    fn heard_at(&self, p: &ProjectRef, s: &SequenceRef, rate: usize) -> Vec<f32> {
        let mut y = vec![0.0f32; 12 * rate * 2];
        let o = pn_audio::RenderOpts { meters: false, edge_ms: 0.0, ..pn_audio::RenderOpts::offline() };
        pn_audio::Mixer::new(rate as u32).render(p, s, 0, &mut y, &*self.app.engine.sound.assets, &o);
        y
    }
    fn heard(&self) -> Vec<f32> {
        self.heard_at(&self.app.project(), &self.seq(), SR)
    }
    /// The same timeline, whose clips play the file that has the samples and have no repairs.
    fn wanted_at(&self, rate: usize) -> Vec<f32> {
        let mut p = Project::clone(&self.app.project());
        for q in p.sequences.values_mut() {
            for t in &mut Arc::make_mut(q).audio {
                for c in &mut Arc::make_mut(t).clips {
                    let c = Arc::make_mut(c);
                    c.afx.retain(|e| e.kind != "sample_repair");
                    if c.media == 7 {
                        c.media = 8
                    }
                }
            }
        }
        let p = Arc::new(p);
        self.heard_at(&p, p.active().unwrap(), rate)
    }
    fn repair(&self) {
        self.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{AT}smp"), "samples": drawn()}));
    }
}
#[track_caller]
fn same(a: &[f32], b: &[f32], what: &str) {
    if let Some(i) = (0..a.len()).find(|i| a[*i] != b[*i]) {
        panic!("{what}: frame {} side {}: {} and {}", i / 2, i % 2, a[i], b[i])
    }
}
/// A repair and what comes after it, and the same the other way round, are the same clip of the mended file.
#[test]
fn a_clip_sounds_as_one_of_a_file_that_has_the_samples() {
    let warp = |r: &Rig| {
        r.run("keyframe", json!({"op": "add", "target": "clip:30", "param": "warp", "at": 4.0}));
        r.run("keyframe", json!({"op": "move", "target": "clip:30", "param": "warp", "at": 4.0, "to": 5.0}));
    };
    let one = |tool: &'static str, v: Value| move |r: &Rig| _ = r.run(tool, v.clone());
    let cases: Vec<(&str, Box<dyn Fn(&Rig)>)> = vec![
        ("nothing", Box::new(|_: &Rig| {})),
        ("head trimmed", Box::new(one("trim", json!({"op": "resize", "clip": "clip:30", "edge": "head", "delta": "1"})))),
        ("moved", Box::new(one("edit", json!({"op": "move", "clips": ["clip:30"], "dt": "2"})))),
        ("cut", Box::new(one("edit", json!({"op": "split", "clips": ["clip:30"], "at": "1"})))),
        ("cut in the middle of it", Box::new(|r: &Rig| {
            r.run("edit", json!({"op": "split", "clips": ["clip:30"], "at": "2"}));
        })),
        ("slipped", Box::new(|r: &Rig| {
            r.run("trim", json!({"op": "resize", "clip": "clip:30", "edge": "tail", "delta": "-2"}));
            r.run("trim", json!({"op": "slip", "clips": ["clip:30"], "delta": "1"}));
        })),
        ("a part of a frame", Box::new(one("nudge", json!({"op": "sound", "clips": ["clip:30"], "by": "101smp", "how": "move"})))),
        ("twice as fast", Box::new(one("speed", json!({"op": "set", "clips": ["clip:30"], "speed": 2.0})))),
        ("slower, as a tape is", Box::new(one("speed", json!({"op": "set", "clips": ["clip:30"], "speed": 0.7, "preserve_pitch": false})))),
        ("slower", Box::new(one("speed", json!({"op": "set", "clips": ["clip:30"], "speed": 0.7})))),
        ("backwards", Box::new(one("speed", json!({"op": "set", "clips": ["clip:30"], "percent": -100})))),
        ("backwards and fast", Box::new(|r: &Rig| {
            r.run("speed", json!({"op": "set", "clips": ["clip:30"], "percent": -150}));
        })),
        ("a ramp", Box::new(one("speed", json!({"op": "curve", "clips": ["clip:30"], "keys": [{"t": 0, "percent": 60}, {"t": 4, "percent": 180}]})))),
        ("a warp marker", Box::new(warp)),
        ("in another pitch", Box::new(one("param_set", json!({"target": "clip:30", "values": {"pitch": 3}})))),
        ("frozen", Box::new(|r: &Rig| freeze(r))),
        ("with an effect in front", Box::new(|r: &Rig| {
            r.app.engine.doc.edit("", "", |p| {
                let e = Effect::new(p.new_id(), "soft_clip");
                p.clip_mut(p.active_sequence, 30)?.afx.insert(0, e);
                Ok(())
            }).unwrap();
        })),
        ("a delay of the track", Box::new(one("param_set", json!({"target": "track:A1", "values": {"delay": 12.0}})))),
        ("a compound clip", Box::new(one("compound", json!({"op": "create", "clips": ["clip:30"], "name": "inside"})))),
    ];
    let mut changed = 0;
    for (what, act) in &cases {
        for after in [true, false] {
            let r = rig("same", 2, None, ChannelFormat::Stereo);
            let quiet = r.call("history", json!({"op": "list"})).is_ok();
            assert!(quiet);
            if after {
                r.repair();
                act(&r)
            } else {
                // what is done first: the place on the timeline is another one (found from the content)
                act(&r);
                let s = r.seq();
                let Some(c) = s.clip(30).filter(|c| !c.freeze && c.remap.is_empty() && c.speed == 1.0 && !c.reverse && c.source_range().0 <= Time::SECOND * 2 && c.source_range().1 > Time::from_secs(2.1)) else { continue };
                if c.start.to_scale(SR as i64) * 14700 != c.start.0 {
                    continue;
                }
                let at = (c.start - c.src_in).to_scale(SR as i64) + AT as i64;
                r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{at}smp"), "samples": drawn()}));
            }
            let (got, want) = (r.heard(), r.wanted_at(SR));
            same(&got, &want, what);
            let bare = {
                let mut p = Project::clone(&r.app.project());
                for q in p.sequences.values_mut() {
                    for t in &mut Arc::make_mut(q).audio {
                        t_clean(t)
                    }
                }
                let p = Arc::new(p);
                r.heard_at(&p, p.active().unwrap(), SR)
            };
            changed += (bare != got) as usize;
            assert!(bare != got || matches!(*what, "frozen"), "{what}: nothing is repaired");
        }
    }
    assert!(changed > 20, "{changed}");
}
fn freeze(r: &Rig) {
    r.app.engine.doc.edit("", "", |p| {
        p.clip_mut(p.active_sequence, 30)?.freeze = true;
        Ok(())
    }).unwrap();
}
fn t_clean(t: &mut TrackRef) {
    for c in &mut Arc::make_mut(t).clips {
        Arc::make_mut(c).afx.retain(|e| e.kind != "sample_repair")
    }
}
/// Every channel of the recording has its own samples, on whatever track and however its channels are heard; one channel alone leaves the others.
#[test]
fn every_channel_has_its_own() {
    for (channels, format) in [(1, ChannelFormat::Stereo), (2, ChannelFormat::Stereo), (2, ChannelFormat::Mono), (6, ChannelFormat::Stereo), (6, ChannelFormat::Surround51), (8, ChannelFormat::Adaptive)] {
        for mode in [0u8, 2, 3, 5] {
            let r = rig("channels", channels, None, format);
            r.app.engine.doc.edit("", "", |p| {
                p.clip_mut(p.active_sequence, 30)?.channel_mode = mode;
                Ok(())
            }).unwrap();
            r.repair();
            same(&r.heard(), &r.wanted_at(SR), &format!("{channels} {format:?} {mode}"));
            // filled in: each from what is around it in itself
            let x = recording(channels, 6, 3);
            r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "144000smp", "to": "144016smp"}));
            let edits = samples::from_text(r.clip().afx[0].params.text("edits"));
            for k in 0..channels {
                let mut own: Vec<f32> = x.iter().skip(k).step_by(channels).copied().skip(144_000 - 1024).take(2048 + 16).collect();
                assert!(pn_audio::fx::mend(&mut own, 1024, 1040));
                let e = edits.iter().find(|e| e.start == 144_000 && e.channel as usize == k + 1).unwrap_or_else(|| panic!("{channels} {k}"));
                assert!(e.values.iter().zip(&own[1024..1040]).all(|(a, b)| (a - b).abs() < 1e-5), "{channels} {format:?} {mode}: channel {k}");
            }
        }
    }
    // one side
    for (side, k) in [("left", 0), ("right", 1)] {
        let r = rig("side", 2, Some(k), ChannelFormat::Stereo);
        r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{AT}smp"), "samples": drawn(), "channels": side}));
        same(&r.heard(), &r.wanted_at(SR), side);
        // of the sides changed over, the other channel
        let r = rig("swapped", 2, Some(1 - k), ChannelFormat::Stereo);
        r.app.engine.doc.edit("", "", |p| {
            p.clip_mut(p.active_sequence, 30)?.channel_order = vec![2, 1];
            Ok(())
        }).unwrap();
        r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{AT}smp"), "samples": drawn(), "channels": side}));
        same(&r.heard(), &r.wanted_at(SR), "swapped");
    }
    let r = rig("one", 1, None, ChannelFormat::Stereo);
    let e = r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "2", "samples": [0.5], "channels": "left"}));
    assert!(e.contains("both sides"), "{e}");
}
/// What is repaired of a clip that is retimed is the recording at the place that is heard there.
#[test]
fn a_retimed_clip_is_repaired_in_its_recording() {
    // twice as fast: 4000 samples at 1 s are 8000 of the recording, from 2 s on: too many at once; 200 are 400
    let r = rig("retimed", 2, None, ChannelFormat::Stereo);
    r.run("speed", json!({"op": "set", "clips": ["clip:30"], "speed": 2.0}));
    let e = r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "48000smp", "to": "52000smp"}));
    assert!(e.contains("8000 samples at once"), "{e}");
    let o = r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "48000smp", "to": "48200smp"}));
    assert_eq!((&o["samples"], &o["recorded_from_smp"]), (&json!(400), &json!(96_000)), "{o}");
    // given ones are those of the recording, one by one
    let r = rig("given", 2, None, ChannelFormat::Stereo);
    r.run("speed", json!({"op": "set", "clips": ["clip:30"], "speed": 2.0}));
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "48000smp", "samples": drawn()}));
    same(&r.heard(), &r.wanted_at(SR), "fast");
    // backwards the first that is heard is the last of them
    let r = rig("back", 2, None, ChannelFormat::Stereo);
    r.run("speed", json!({"op": "set", "clips": ["clip:30"], "percent": -100}));
    let from = 6 * SR - AT - 40;
    let mut turned = drawn();
    turned.reverse();
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{from}smp"), "samples": turned}));
    same(&r.heard(), &r.wanted_at(SR), "backwards");
    let o = r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{from}smp"), "to": format!("{}smp", from + 40)}));
    assert_eq!((&o["samples"], &o["recorded_from_smp"]), (&json!(40), &json!(AT)), "{o}");
    // what stands still has none
    let r = rig("still", 2, None, ChannelFormat::Stereo);
    freeze(&r);
    let e = r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "1", "samples": [0.5]}));
    assert!(e.contains("stands still"), "{e}");
    // out of the recording that is played
    let r = rig("out", 2, None, ChannelFormat::Stereo);
    assert!(r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "287990smp", "samples": drawn()})).contains("not inside"));
    r.run("speed", json!({"op": "set", "clips": ["clip:30"], "speed": 2.0}));
    assert!(r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "143990smp", "samples": drawn()})).contains("not inside"));
}
/// Another recording in the place of the clip has none of them, and that is said; the one they are of has them again.
#[test]
fn another_recording_has_none_of_them() {
    let bare = |r: &Rig| {
        let mut p = Project::clone(&r.app.project());
        for q in p.sequences.values_mut() {
            Arc::make_mut(q).audio.iter_mut().for_each(t_clean)
        }
        let p = Arc::new(p);
        r.heard_at(&p, p.active().unwrap(), SR)
    };
    let r = rig("another", 2, None, ChannelFormat::Stereo);
    r.repair();
    let o = r.run("place", json!({"source": {"media": "media:9"}, "mode": "replace", "at": "0", "audio_track": "A1"}));
    assert_eq!(r.clip().media, 9, "{o}");
    assert!(o["warnings"].to_string().contains("plays another recording"), "{o}");
    same(&r.heard(), &bare(&r), "replaced");
    // and gets its own, in an effect of its own
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "48000smp", "samples": drawn()}));
    let k = r.clip().afx.iter().filter(|e| e.kind == "sample_repair").count();
    assert_eq!(k, 2);
    assert!(r.heard() != bare(&r));
    r.run("history", json!({"op": "undo"}));
    r.run("history", json!({"op": "undo"}));
    same(&r.heard(), &r.wanted_at(SR), "the first one again");
    // not said again by what does not change it
    r.run("history", json!({"op": "redo"}));
    let o = r.run("edit", json!({"op": "move", "clips": ["clip:30"], "dt": "1"}));
    assert!(!o["warnings"].to_string().contains("another recording"), "{o}");
}
/// What is filled in goes by what is around it as it is now: with what was repaired there before.
#[test]
fn what_is_around_it_is_repaired_already() {
    let r = rig("around", 2, None, ChannelFormat::Stereo);
    r.repair();
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{}smp", AT + 40), "to": format!("{}smp", AT + 56)}));
    let x = mended(&recording(2, 6, 3), 2, None);
    let edits = samples::from_text(r.clip().afx[0].params.text("edits"));
    for k in 0..2 {
        let mut own: Vec<f32> = x.iter().skip(k).step_by(2).copied().skip(AT + 40 - 1024).take(2048 + 16).collect();
        assert!(pn_audio::fx::mend(&mut own, 1024, 1040));
        let e = edits.iter().find(|e| e.start == AT as i64 + 40 && e.channel as usize == k + 1).unwrap();
        assert!(e.values.iter().zip(&own[1024..1040]).all(|(a, b)| (a - b).abs() < 1e-5), "channel {k}");
    }
}
/// At other sampling rates they are at the same place, and nowhere else.
#[test]
fn at_other_rates_they_are_there() {
    for rate in [44_100usize, 96_000] {
        let r = rig("rates", 2, None, ChannelFormat::Stereo);
        let bare = r.heard_at(&r.app.project(), &r.seq(), rate);
        r.repair();
        let y = r.heard_at(&r.app.project(), &r.seq(), rate);
        let at = |i: usize| i as f64 * rate as f64 / SR as f64;
        let other: Vec<usize> = (0..y.len() / 2).filter(|i| y[i * 2] != bare[i * 2]).collect();
        let (a, b) = (*other.first().unwrap() as f64, *other.last().unwrap() as f64);
        assert!((a - at(AT)).abs() <= 2.0 && (b - at(AT + 39)).abs() <= 2.0, "{rate}: {a} to {b}");
    }
}
/// Edits of earlier builds say no recording: they mean what was heard, at the time of the clip, and lie there still.
#[test]
fn those_of_earlier_builds_lie_where_they_lay() {
    let r = rig("older", 2, None, ChannelFormat::Stereo);
    r.run("speed", json!({"op": "set", "clips": ["clip:30"], "speed": 0.7, "preserve_pitch": false}));
    let bare = r.heard();
    let old = samples::SampleEdit { start: 50_000, channel: 1, values: vec![0.5; 20] };
    r.app.engine.doc.edit("", "", |p| {
        let mut e = Effect::new(p.new_id(), "sample_repair");
        e.params.set_text("edits", &samples::to_text(None, &[old]));
        p.clip_mut(p.active_sequence, 30)?.afx.push(e);
        Ok(())
    }).unwrap();
    let y = r.heard();
    for i in 0..y.len() / 2 {
        let there = (50_000..50_020).contains(&i);
        let gain = y[50_000 * 2] / 0.5;
        assert!(if there { (y[i * 2] - 0.5 * gain).abs() < 1e-6 } else { y[i * 2] == bare[i * 2] } && y[i * 2 + 1] == bare[i * 2 + 1], "{i}");
    }
    // a new one is of the recording, in an effect of its own
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "60000smp", "samples": [0.1, 0.2]}));
    let c = r.clip();
    let of: Vec<bool> = c.afx.iter().map(|e| samples::recording(e.params.text("edits")).is_some()).collect();
    assert_eq!(of, [true, false]);
}
/// What is playing has them as soon as they are made, also where it plays the clip stretched.
#[test]
fn what_is_playing_has_them() {
    for speed in [1.0, 0.8] {
        let r = rig("playing", 2, None, ChannelFormat::Stereo);
        if speed != 1.0 {
            r.run("speed", json!({"op": "set", "clips": ["clip:30"], "speed": speed}));
        }
        // (the effect is there already, with others, which lie behind)
        r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{}smp", (260_000.0 / speed) as i64), "samples": [0.1, 0.2]}));
        let o = pn_audio::RenderOpts { meters: false, edge_ms: 0.0, ..pn_audio::RenderOpts::offline() };
        let mut m = pn_audio::Mixer::new(SR as u32);
        let mut y = vec![0.0f32; 12 * SR * 2];
        let (a, b) = y.split_at_mut(SR * 2);
        m.render(&r.app.project(), &r.seq(), 0, a, &*r.app.engine.sound.assets, &o);
        let from = (AT as f64 / speed) as i64;
        r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{from}smp"), "samples": drawn()}));
        m.render(&r.app.project(), &r.seq(), SR as i64, b, &*r.app.engine.sound.assets, &o);
        let want = r.wanted_at(SR);
        let (x, z) = (SR * 2 * 3 / 2, SR * 2 * 4);
        let far = y[x..z].iter().zip(&want[x..z]).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
        assert!(far < if speed == 1.0 { 1e-6 } else { 0.5 }, "{speed}: {far}");
        // (they are there at all)
        let at = (AT as f64 / speed) as usize * 2;
        assert!(y[at..at + 80].iter().zip(&want[at..at + 80]).all(|(a, b)| (a - b).abs() < 0.1), "{speed}");
    }
}
/// Drawn again in the same place, in parts and on one side: the newest one is heard.
#[test]
fn the_newest_one_is_heard() {
    let r = rig("newest", 2, None, ChannelFormat::Stereo);
    let x = recording(2, 6, 3);
    let mut want: Vec<[f32; 2]> = (0..200).map(|i| [x[(AT + i) * 2], x[(AT + i) * 2 + 1]]).collect();
    let gain = {
        let y = r.heard();
        y[AT * 2 + 2] / want[1][0]
    };
    let mut seed = 5u32;
    let mut any = |n: u32| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (seed >> 8) % n
    };
    for k in 0..60 {
        let (a, n, side) = (any(160) as usize, 1 + any(39) as usize, any(3));
        let v: Vec<f32> = (0..n).map(|i| (k * 40 + i) as f32 / 4000.0).collect();
        let on = ["both", "left", "right"][side as usize];
        r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{}smp", AT + a), "samples": v, "channels": on}));
        for (i, s) in v.iter().enumerate() {
            if side != 2 {
                want[a + i][0] = *s
            }
            if side != 1 {
                want[a + i][1] = *s
            }
        }
        let y = r.heard();
        for (i, w) in want.iter().enumerate() {
            let g = [y[(AT + i) * 2] / gain, y[(AT + i) * 2 + 1] / gain];
            assert!((g[0] - w[0]).abs() < 1e-5 && (g[1] - w[1]).abs() < 1e-5, "{k}: sample {i}: {g:?} not {w:?}");
        }
    }
    let e = samples::from_text(r.clip().afx[0].params.text("edits"));
    assert!(e.iter().map(|e| e.values.len()).sum::<usize>() <= 400, "what is not heard is not kept");
}
/// At another sampling rate, of a file of another rate, inside of another project, and after an archive that cuts its media.
#[test]
fn it_stays_when_the_project_travels() {
    let r = rig("travel", 2, None, ChannelFormat::Stereo);
    r.repair();
    // saved and opened
    let heard = r.heard();
    let path = r.dir.join("存.pounce");
    r.run("project", json!({"op": "save_as", "path": path}));
    let q = App::new(Engine::new());
    q.engine.sound.set_silent();
    q.call(&Ctx { actor: "agent:test", ..Ctx::none() }, "project", json!({"op": "open", "path": path})).unwrap();
    let q = Rig { app: q, dir: r.dir.join("none") };
    same(&q.heard(), &heard, "opened");
    // pasted where the numbers of the media are others
    let mut p = Project { uuid: new_uuid(), next_id: 5000, ..Default::default() };
    for k in 0..12 {
        p.add_media(MediaItem { id: 3 + k, name: format!("other {k}"), path: format!("/nowhere/{k}.wav"), info: MediaInfo { duration: Time::SECOND, audio: vec![AudioStream { channels: 2, sample_rate: 48000, duration: Time::SECOND, ..Default::default() }], ..Default::default() }, ..Default::default() });
    }
    let t = Arc::new(Track { id: 220, kind: TrackKind::Audio, ..Default::default() });
    let v = Arc::new(Track { id: 221, kind: TrackKind::Video, ..Default::default() });
    let s = p.add_sequence(Sequence { name: "U".into(), rate: FrameRate::new(25, 1), width: 1920, height: 1080, video: vec![v], audio: vec![t], ..Default::default() });
    p.active_sequence = s;
    let clip = edit::copy_clips(&r.app.project(), r.seq().id, &[30]).unwrap();
    edit::paste_clips(&mut p, s, &clip, Time::ZERO, edit::PlaceMode::Overwrite, 0).unwrap();
    let p = Arc::new(p);
    let c = p.active().unwrap().audio[0].clips[0].clone();
    assert!(c.media > 14, "{}", c.media);
    same(&r.heard_at(&p, p.active().unwrap(), SR), &heard, "pasted");
    // an archive that cuts the media: places are counted from the new beginning
    let mut z = Project::clone(&r.app.project());
    let id = z.active_sequence;
    {
        let c = z.clip_mut(id, 30).unwrap();
        (c.src_in, c.dur) = (Time::SECOND, Time::SECOND * 4);
    }
    let z = Arc::new(z);
    let before = r.heard_at(&z, z.active().unwrap(), SR);
    let mut y = Project::clone(&z);
    let cut = r.dir.join("cut.wav");
    let x = recording(2, 6, 3);
    pn_audio::offline::write_wav(&cut, SR as u32, 2, 32, &x[SR..SR * 11]).unwrap();
    pn_engine::carry::package::shift(&mut y, 7, &pn_engine::carry::package::Cut { from: Time::from_secs(0.5), to: Time::from_secs(5.5) });
    y.media_mut(7).unwrap().path = cut.to_string_lossy().into();
    let y = Arc::new(y);
    same(&r.heard_at(&y, y.active().unwrap(), SR), &before, "cut");
}
/// What was repaired of a multicam clip is of its angle, and of the recording when it is flattened.
#[test]
fn an_angle_has_its_own_samples() {
    let r = rig("angles", 2, None, ChannelFormat::Stereo);
    // a multicam timeline of the first and the third recording, half a second apart
    r.app.engine.doc.edit("", "", |p| {
        let lane = |p: &mut Project, media: Id, start: Time| {
            let c = Clip { id: p.new_id(), media, name: "angle".into(), start, dur: Time::SECOND * 5, src_in: Time::from_secs(0.25), ..Default::default() };
            Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(c)], ..Default::default() })
        };
        let audio = vec![lane(p, 7, Time::from_secs(0.5)), lane(p, 9, Time::ZERO)];
        let m = p.add_sequence(Sequence { name: "M".into(), rate: FrameRate::new(25, 1), width: 1920, height: 1080, multicam: true, audio, ..Default::default() });
        let c = p.clip_mut(p.active_sequence, 30)?;
        (c.kind, c.media, c.sequence, c.dur, c.name) = (ClipKind::Multicam, 0, m, Time::SECOND * 5, "cam".into());
        Ok(())
    }).unwrap();
    // 2 s of the recording is heard at 2.25 s
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": format!("{}smp", AT + 12_000), "samples": drawn()}));
    let heard = r.heard();
    same(&heard, &r.wanted_at(SR), "multicam");
    // the other angle has none of them
    r.run("multicam", json!({"op": "switch", "clip": "clip:30", "angle": 1, "at": "0"}));
    if r.clip().angle == 1 {
        same(&r.heard(), &r.wanted_at(SR), "the other angle");
        let mut p = Project::clone(&r.app.project());
        Arc::make_mut(p.sequences.get_mut(&r.seq().id).unwrap()).audio.iter_mut().for_each(t_clean);
        let p = Arc::new(p);
        same(&r.heard(), &r.heard_at(&p, p.active().unwrap(), SR), "the other angle has them");
        r.run("history", json!({"op": "undo"}));
    } else {
        panic!("the angle is the first one still")
    }
    // on a track of more channels it is every channel of its angle: those are repaired in the recording, and what was repaired of two sides is on the first two alone
    let edits = |r: &Rig| r.clip().afx[0].params.text("edits").to_string();
    let was = edits(&r);
    r.app.engine.doc.edit("", "", |p| {
        p.track_mut(p.active_sequence, 20)?.feed.format = ChannelFormat::Surround51;
        p.clip_mut(p.active_sequence, 30)?.stream = ALL_STREAMS;
        Ok(())
    }).unwrap();
    let e = r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "1", "samples": [0.5]}));
    assert!(e.contains("every channel") && edits(&r) == was, "{e}");
    assert!(r.app.engine.doc.undo());
    // flattened it sounds the same, also when it is slipped afterwards
    r.run("multicam", json!({"op": "flatten", "clips": ["clip:30"]}));
    let s = r.seq();
    assert!(s.track(20).unwrap().clips.iter().all(|c| c.kind == ClipKind::Media), "flattened");
    same(&r.heard(), &r.wanted_at(SR), "flattened");
    same(&r.heard(), &heard, "as before");
}
