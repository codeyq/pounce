//! aud-layers and aud-tools by command: tracks that are armed, layers and what is promoted from them, folders of tracks, batch fades, zero crossings, samples made anew.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const SR: u32 = 48000;
struct Rig {
    app: Arc<App>,
    dir: PathBuf,
}
impl Drop for Rig {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
fn noise(seed: u32, n: usize) -> Vec<f32> {
    let mut x = seed.wrapping_mul(0x9e3779b9) | 1;
    (0..n)
        .map(|_| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            (x as f32 / u32::MAX as f32 - 0.5) * 0.4
        })
        .collect()
}
fn tone(f: f64, secs: f64) -> Vec<f32> {
    (0..(secs * SR as f64) as usize).map(|i| (i as f64 * 2.0 * std::f64::consts::PI * f / SR as f64).sin() as f32 * 0.3).collect()
}
/// Every sound (mono) is a medium (from 7 on) and a clip (from 30 on) on a track of its own (from 20 on), from the beginning on; V1 is 10.
fn rig(name: &str, sounds: &[Vec<f32>]) -> Rig {
    let dir = std::env::temp_dir().join(format!("pn-b-sound-layers-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let mut p = Project { uuid: new_uuid(), next_id: 1000, ..Default::default() };
    p.path = dir.join("l.pounce").to_string_lossy().into_owned();
    let mut audio = vec![];
    for (k, x) in sounds.iter().enumerate() {
        let k = k as u64;
        let f = dir.join(format!("{k}.wav"));
        pn_audio::offline::write_wav(&f, SR, 1, 32, x).unwrap();
        let dur = Time::from_scale(x.len() as i64, SR as i64);
        let a = vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: SR, layout: "mono".into(), duration: dur, ..Default::default() }];
        p.add_media(MediaItem { id: 7 + k, name: format!("{k}.wav"), path: f.to_string_lossy().into(), info: MediaInfo { duration: dur, audio: a, ..Default::default() }, ..Default::default() });
        let c = Arc::new(Clip { id: 30 + k, media: 7 + k, name: format!("sound {k}"), dur, ..Default::default() });
        audio.push(Arc::new(Track { id: 20 + k, kind: TrackKind::Audio, clips: vec![c], ..Default::default() }));
    }
    let v = Arc::new(Track { id: 10, kind: TrackKind::Video, ..Default::default() });
    p.active_sequence = p.add_sequence(Sequence { name: "T".into(), rate: FrameRate::new(25, 1), width: 1920, height: 1080, video: vec![v], audio, ..Default::default() });
    let e = Engine::with(Document::new(p));
    e.sound.set_silent();
    let app = App::new(e);
    // (what is asked here is not whether the person lets an agent record: b_listen)
    app.allow("record").unwrap();
    Rig { app, dir }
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
        match self.call(tool, v.clone()) {
            Ok(o) => panic!("{tool} {v} was taken: {o}"),
            Err(e) => e,
        }
    }
    fn seq(&self) -> SequenceRef {
        self.app.project().active().unwrap().clone()
    }
    /// Left side of what is heard, without the safety of edges.
    fn sound(&self, from: i64, n: usize) -> Vec<f32> {
        let p = self.app.project();
        let mut y = vec![0.0f32; n * 2];
        let o = pn_audio::RenderOpts { meters: false, edge_ms: 0.0, ..pn_audio::RenderOpts::offline() };
        pn_audio::Mixer::new(SR).render(&p, &self.seq(), from, &mut y, &*self.app.engine.sound.assets, &o);
        y.as_chunks::<2>().0.iter().map(|f| f[0]).collect()
    }
}

/// Tracks are armed and recorded together; what is recorded over the marks becomes layers (the rest of it: pn-engine, takes).
#[test]
fn tracks_are_armed_and_a_loop_becomes_layers() {
    let r = rig("arm", &[tone(300.0, 8.0), tone(400.0, 8.0)]);
    let f = pn_audio::record::Fake::new(2, 48000.0);
    r.app.engine.voice.set_fake(Some(f.clone()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let h = {
        let (f, s) = (f.clone(), stop.clone());
        std::thread::spawn(move || {
            while !s.load(std::sync::atomic::Ordering::Acquire) {
                let x: Vec<f32> = (0..480).flat_map(|_| [0.1, -0.2]).collect();
                f.push(&x, pn_audio::record::Recorder::now());
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        })
    };
    let o = r.run("audio_record", json!({"op": "arm", "tracks": ["A1", "A2"]}));
    assert_eq!(o["armed"], json!([{"track": "A1", "input": 1}, {"track": "A2", "input": 2}]));
    let o = r.run("audio_record", json!({"op": "arm", "tracks": ["A1", "A2"], "inputs": [2, 1]}));
    assert_eq!(o["armed"], json!([{"track": "A1", "input": 2}, {"track": "A2", "input": 1}]));
    assert_eq!(r.run("audio_record", json!({"op": "state"}))["armed"], o["armed"]);
    assert!(r.refused("audio_record", json!({"op": "arm", "tracks": ["A1", "A2"], "inputs": [2]})).contains("1 channels for 2 tracks"));
    assert!(r.refused("audio_record", json!({"op": "arm", "tracks": ["V1"]})).contains("no audio track"));
    let o = r.run("audio_record", json!({"op": "arm", "tracks": ["none"]}));
    assert_eq!(o["armed"], json!([]));
    assert!(r.refused("audio_record", json!({"op": "start", "at": "0"})).contains("arm"));
    // a loop is over the marks, and says so
    assert!(r.refused("audio_record", json!({"op": "start", "tracks": ["A1"], "at": "1", "until": "2", "loop": true})).contains("marks"));
    assert!(r.refused("audio_record", json!({"op": "start", "tracks": ["A1"], "passes": 2})).contains("loop=true"));
    r.run("audio_record", json!({"op": "arm", "tracks": ["A1", "A2"], "inputs": [2, 1]}));
    r.run("timeline", json!({"op": "set_range", "in": "1", "out": "2"}));
    let before = r.seq();
    r.run("audio_record", json!({"op": "start", "loop": true, "passes": 2, "preroll": 0, "count": 0, "name": "Take"}));
    let t0 = std::time::Instant::now();
    while r.app.engine.voice.busy() && t0.elapsed().as_secs() < 60 {
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    stop.store(true, std::sync::atomic::Ordering::Release);
    h.join().unwrap();
    let st = r.run("audio_record", json!({"op": "state"}));
    assert_eq!(st["error"], "", "{st}");
    let s = r.seq();
    for (t, ch) in [(20, 5u8), (21, 4)] {
        let l: Vec<_> = s.layers(t).collect();
        assert_eq!(l.len(), 3, "two passes and what was there");
        let home = s.track(t).unwrap();
        let c = home.clips.iter().find(|c| c.start == Time::SECOND).unwrap();
        assert_eq!((c.channel_mode, c.end()), (ch, Time::SECOND * 2));
    }
    let l = r.run("audio_record", json!({"op": "layers", "track": "A1"}));
    assert_eq!(l["layers"].as_array().unwrap().len(), 3, "{l}");
    // the undo of all of it is one step
    r.app.engine.doc.undo();
    assert_eq!(*r.seq(), *before);
}
/// A layer is heard by the listener alone and changes nothing of the project; what is promoted is the layer to the last bit, with crossfades where it joins.
#[test]
fn layers_are_auditioned_and_promoted() {
    let (a, b) = (noise(1, 4 * SR as usize), noise(2, 4 * SR as usize));
    let r = rig("promote", &[a, b, noise(3, 4 * SR as usize)]);
    r.run("track", json!({"op": "set", "track": "A1", "values": {"name": "Voice"}}));
    let alone = r.sound(0, 4 * SR as usize);
    let o = r.run("audio_record", json!({"op": "layer", "track": "A2", "of": "A1", "name": "Second"}));
    assert_eq!(o["track"], "A2");
    assert!(r.refused("audio_record", json!({"op": "layer", "track": "A1", "of": "A3"})).contains("layers itself"));
    assert!(r.refused("audio_record", json!({"op": "layer", "track": "A3", "of": "A2"})).contains("none itself"));
    assert!(r.refused("audio_record", json!({"op": "promote", "layer": "A3", "from": "1", "to": "2"})).contains("no layer"));
    for (from, to, why) in [("marker:nix", "2", "nix"), ("1", "marker:nix", "nix"), ("9999", "2", "02:46:39"), ("2", "1", "")] {
        let e = r.refused("audio_record", json!({"op": "promote", "layer": "A2", "from": from, "to": to}));
        assert!(e.contains(why), "{from} {to}: {e}");
    }
    // not heard, not measured, not rendered
    let without = r.sound(0, 4 * SR as usize);
    assert_ne!(alone, without);
    let before = r.seq();
    // the listener hears it instead of its track
    let pl = r.app.engine.sound.player().unwrap().clone();
    let o = r.run("audio_record", json!({"op": "audition", "track": "A1", "layer": "A2"}));
    assert_eq!(o["layers"][0]["auditioned"], true, "{o}");
    assert_eq!(pl.auditions(), [(20, 21)]);
    assert_eq!(r.run("audio_record", json!({"op": "state"}))["auditions"], json!([{"track": "A1", "layer": "A2"}]));
    assert!(r.refused("audio_record", json!({"op": "audition", "track": "A1", "layer": "A3"})).contains("no layer of"));
    let render = |of: Vec<(Id, Id)>, offline: bool| {
        let p = r.app.project();
        let mut y = vec![0.0f32; SR as usize];
        let o = pn_audio::RenderOpts { meters: false, offline, edge_ms: 0.0, audition: of, ..pn_audio::RenderOpts::offline() };
        pn_audio::Mixer::new(SR).render(&p, &r.seq(), 0, &mut y, &*r.app.engine.sound.assets, &o);
        y
    };
    assert_eq!(render(vec![(20, 21)], true), render(vec![], true), "a render has nothing of it");
    let swapped = {
        let p = r.app.project();
        let mut s = (*r.seq()).clone();
        let clips = s.track(21).unwrap().clips.clone();
        s.track_mut(20).unwrap().clips = clips;
        let mut y = vec![0.0f32; SR as usize];
        let o = pn_audio::RenderOpts { meters: false, edge_ms: 0.0, ..pn_audio::RenderOpts::offline() };
        pn_audio::Mixer::new(SR).render(&p, &Arc::new(s), 0, &mut y, &*r.app.engine.sound.assets, &o);
        y
    };
    assert_eq!(render(vec![(20, 21)], false), swapped, "the listener hears the layer through the strip of the track");
    assert_ne!(render(vec![], true), swapped);
    assert_eq!(*r.seq(), *before);
    r.run("audio_record", json!({"op": "audition", "track": "A1", "layer": "none"}));
    assert!(pl.auditions().is_empty());
    // promoted without a crossfade: the layer, to the last bit, and beside it the track as it was
    let (f, t) = (SR as usize, 2 * SR as usize);
    let o = r.run("audio_record", json!({"op": "promote", "layer": "A2", "from": "1", "to": "2", "crossfade": "0"}));
    assert_eq!(o["clips"].as_array().unwrap().len(), 1, "{o}");
    let got = r.sound(0, 4 * SR as usize);
    let mono = |id: Id| -> Vec<f32> {
        // what the track sounds like with these clips, everything else as it is
        let p = r.app.project();
        let mut s = (*before).clone();
        let clips = s.track(id).unwrap().clips.clone();
        s.track_mut(20).unwrap().clips = clips;
        let mut y = vec![0.0f32; 8 * SR as usize];
        let o = pn_audio::RenderOpts { meters: false, edge_ms: 0.0, ..pn_audio::RenderOpts::offline() };
        pn_audio::Mixer::new(SR).render(&p, &Arc::new(s), 0, &mut y, &*r.app.engine.sound.assets, &o);
        y.as_chunks::<2>().0.iter().map(|f| f[0]).collect()
    };
    let (layer, own) = (mono(21), mono(20));
    assert_eq!(got[f..t], layer[f..t], "the promoted range is the layer");
    assert_eq!((&got[..f], &got[t..]), (&own[..f], &own[t..]), "what is beside it is as it was");
    assert_ne!(got[f..t], own[f..t]);
    assert_eq!(r.seq().track(21).unwrap().clips, before.track(21).unwrap().clips, "the layer keeps it");
    r.app.engine.doc.undo();
    assert_eq!(*r.seq(), *before);
    // with a crossfade at both ends: between the fades the layer, outside of them the track, inside of them both
    let o = r.run("audio_record", json!({"op": "promote", "layer": "A2", "from": "1", "to": "2", "crossfade": "4f"}));
    let s = r.seq();
    let t1 = s.track(20).unwrap();
    assert_eq!(t1.clips.len(), 3, "{o}");
    let joins: Vec<f64> = t1.clips.iter().filter_map(|c| c.head.as_ref().map(|t| t.dur.secs())).collect();
    assert_eq!(joins, [0.16, 0.16], "{o}");
    let x = r.sound(0, 4 * SR as usize);
    let half = (0.08 * SR as f64) as usize;
    assert_eq!(x[f + half + 1..t - half - 1], layer[f + half + 1..t - half - 1]);
    assert_eq!((&x[..f - half - 1], &x[t + half + 1..]), (&own[..f - half - 1], &own[t + half + 1..]));
    assert!(x[f] != layer[f] && x[f] != own[f]);
    // a layer whose track goes is a track that is not heard, and said so nowhere else
    r.run("track", json!({"op": "remove", "track": "A1"}));
    let s = r.seq();
    let left = s.track(21).unwrap();
    assert!(left.feed.layer_of == 0 && left.muted);
}
/// Folders of tracks.
#[test]
fn tracks_lie_in_folders() {
    let r = rig("folders", &[tone(300.0, 2.0), tone(400.0, 2.0), tone(500.0, 2.0)]);
    let before = r.seq();
    let o = r.run("track", json!({"op": "folder", "tracks": ["A1", "A2"], "name": "Speech"}));
    assert_eq!(o["folders"][0]["name"], "Speech", "{o}");
    assert_eq!(o["folders"][0]["tracks"], json!(["A1", "A2"]));
    let id = o["folders"][0]["folder"].as_str().unwrap().to_string();
    let sound = r.sound(0, 9600);
    let o = r.run("track", json!({"op": "folder", "folder": id, "closed": true, "name": "Dialogue"}));
    assert_eq!((&o["folders"][0]["closed"], &o["folders"][0]["name"]), (&json!(true), &json!("Dialogue")));
    assert_eq!(r.sound(0, 9600), sound, "a folder is for the eye");
    r.run("track", json!({"op": "folder", "track": "A3", "folder": "dialogue"}));
    assert_eq!(r.seq().folders.len(), 1);
    assert!(r.refused("track", json!({"op": "folder", "track": "A3", "folder": "Music"})).contains("Dialogue"));
    assert!(r.refused("track", json!({"op": "folder"})).contains("tracks is required"));
    assert!(r.refused("track", json!({"op": "folder", "folder": "none", "tracks": ["A1"], "closed": true})).contains("no folder"));
    // with its last track it is gone
    r.run("track", json!({"op": "folder", "tracks": ["A1", "A2"], "folder": "none"}));
    assert_eq!(r.seq().folders.len(), 1);
    let o = r.run("track", json!({"op": "folder", "tracks": ["A3"], "folder": "none"}));
    assert_eq!(o["folders"], json!([]));
    assert!(r.seq().folders.is_empty());
    for _ in 0..5 {
        r.app.engine.doc.undo();
    }
    assert_eq!(*r.seq(), *before);
    // the copy of a timeline has its own
    r.run("track", json!({"op": "folder", "tracks": ["A1"], "name": "X"}));
    r.run("timeline", json!({"op": "duplicate"}));
    let p = r.app.project();
    let of: Vec<Id> = p.sequences.values().flat_map(|s| s.folders.iter().map(|f| f.id)).collect();
    assert!(of.len() == 2 && of[0] != of[1], "{of:?}");
    for s in p.sequences.values() {
        assert!(s.tracks().any(|t| s.folder(t.folder).is_some()));
    }
}
/// AN: the lengths of batch fades are exact, to the sample.
#[test]
fn batch_fades_are_exactly_as_long_as_they_were_to_be() {
    let r = rig("batch", &[tone(300.0, 6.0), tone(400.0, 6.0)]);
    // A1: three pieces, the first two join, a gap before the third; A2 whole
    r.run("edit", json!({"op": "split", "clips": ["clip:30"], "at": "2"}));
    let id = r.seq().track(20).unwrap().clips[1].id;
    r.run("edit", json!({"op": "split", "clips": [format!("clip:{id}")], "at": "4"}));
    let last = r.seq().track(20).unwrap().clips[2].id;
    r.run("edit", json!({"op": "move", "clips": [format!("clip:{last}")], "dt": "1"}));
    let ids: Vec<Id> = r.seq().audio.iter().flat_map(|t| t.clips.iter().map(|c| c.id)).collect();
    assert_eq!(ids.len(), 4);
    let all: Vec<String> = ids.iter().map(|i| format!("clip:{i}")).collect();
    let before = r.seq();
    let o = r.run("fade", json!({"op": "batch", "clips": all, "in": "481smp", "out": "1201smp", "crossfade": "6f", "curve_in": "logarithmic"}));
    assert_eq!(o["clips"].as_array().unwrap().len(), 4, "{o}");
    let s = r.seq();
    let smp = |t: Time| t.to_scale(SR as i64);
    let c = |k: usize| s.clip(ids[k]).unwrap();
    // A1, first: free before, joins behind; second the other way round; third free at both ends; A2 as well
    assert_eq!([(smp(c(0).fade_in), smp(c(0).fade_out)), (smp(c(1).fade_in), smp(c(1).fade_out)), (smp(c(2).fade_in), smp(c(2).fade_out)), (smp(c(3).fade_in), smp(c(3).fade_out))], [(481, 0), (0, 1201), (481, 1201), (481, 1201)]);
    assert_eq!(c(1).head.as_ref().map(|t| s.rate.to_frame_round(t.dur)), Some(6));
    assert!(c(0).head.is_none() && c(2).head.is_none() && c(3).head.is_none());
    for t in [c(0).fade_in, c(1).fade_out, c(2).fade_in] {
        assert_eq!(Time::from_scale(smp(t), SR as i64), t, "to the sample, nothing between");
    }
    let curves = |k: usize| { let v = c(k).audio.to_view(schemas::clip_audio(), None); (v["fade_in_curve"].clone(), v["fade_out_curve"].clone()) };
    assert_eq!((curves(0).0, curves(2).0), (json!("logarithmic"), json!("logarithmic")));
    assert_ne!(curves(1).0, json!("logarithmic"), "no fade, no curve");
    let o = r.run("fade", json!({"op": "batch", "clips": ["clip:31"], "in": "100smp", "out": "200smp", "curve": "s_curve"}));
    let v = r.seq().clip(31).unwrap().audio.to_view(schemas::clip_audio(), None);
    assert_eq!((&v["fade_in_curve"], &v["fade_out_curve"]), (&json!("s_curve"), &json!("s_curve")), "{o}");
    r.app.engine.doc.undo();
    r.run("fade", json!({"op": "batch", "clips": ["clip:31"], "out": "200smp", "curve_out": "linear"}));
    assert_eq!(r.seq().clip(31).unwrap().audio.to_view(schemas::clip_audio(), None)["fade_out_curve"], json!("linear"));
    r.app.engine.doc.undo();
    // and is heard that long: the first sample has nothing, the one behind the fade all of it (A1 alone)
    r.run("track", json!({"op": "set", "track": "A2", "values": {"muted": true}}));
    let x = r.sound(0, 4800);
    let y = {
        r.run("fade", json!({"op": "clear", "clips": all}));
        let y = r.sound(0, 4800);
        r.app.engine.doc.undo();
        y
    };
    let parts = |a: &[f32], b: &[f32]| (0..a.len()).filter(|i| (a[*i] - b[*i]).abs() > 1e-6).max();
    let end = parts(&x, &y).unwrap();
    assert!((440..=481).contains(&end), "the fade ends at sample {end}");
    r.app.engine.doc.undo();
    r.app.engine.doc.undo();
    assert_eq!(*r.seq(), *before, "one step");
    // what cannot be says why and leaves all as it was
    let e = r.refused("fade", json!({"op": "batch", "clips": all, "in": "1.5", "out": "1"}));
    assert!(e.contains("together"), "{e}");
    assert!(r.refused("fade", json!({"op": "batch", "clips": all, "crossfade": "481smp"})).contains("whole frames"));
    assert!(r.refused("fade", json!({"op": "batch", "clips": all})).contains("give in"));
    assert!(r.refused("fade", json!({"op": "batch", "clips": all, "in": "-3f"})).contains("negative"));
    assert_eq!(*r.seq(), *before);
}
/// Cuts go to where the wave goes through zero.
#[test]
fn cuts_go_to_zero_crossings() {
    // 100 Hz: it goes through zero every 240 samples, at multiples of it
    let r = rig("zero", &[tone(100.0, 6.0)]);
    r.run("edit", json!({"op": "split", "clips": ["clip:30"], "at": "2"}));
    let (a, b) = { let s = r.seq(); let t = s.track(20).unwrap(); (t.clips[0].id, t.clips[1].id) };
    // off the crossing: the cut by 100 samples, the end by a part of a frame
    r.run("audio_process", json!({"op": "zero_crossing", "clips": [format!("clip:{a}")]}));
    let before = r.seq();
    r.run("nudge", json!({"op": "sound", "clips": [format!("clip:{b}")], "by": "100smp", "how": "roll"}));
    let cut = |r: &Rig| r.seq().clip(b).unwrap().start.to_scale(SR as i64);
    assert_eq!(cut(&r), 96_100);
    let o = r.run("audio_process", json!({"op": "zero_crossing", "clips": [format!("clip:{b}")], "edge": "head"}));
    let moved = o["edges"][0]["moved_smp"].as_i64().unwrap();
    assert!(cut(&r).rem_euclid(240) <= 1 || cut(&r).rem_euclid(240) == 239, "{}: {o}", cut(&r));
    assert_eq!(cut(&r), 96_100 + moved);
    assert!(moved.abs() <= 120, "the nearest one: {moved}");
    let s = r.seq();
    assert_eq!(s.clip(a).unwrap().end(), s.clip(b).unwrap().start, "the cut stays one");
    let x = r.sound(cut(&r) - 1, 2);
    assert!(x[1].abs() < 0.3 * 0.014, "{x:?}");
    // the sound itself stays where it was
    assert_eq!(r.sound(0, 200_000).len(), 200_000);
    let y = r.sound(0, 6 * SR as usize);
    r.app.engine.doc.undo();
    r.app.engine.doc.undo();
    assert_eq!(*r.seq(), *before);
    assert_eq!(y, r.sound(0, 6 * SR as usize), "only the cut moved");
    // where nothing goes through zero it says so and moves nothing
    let q = rig("flat", &[vec![0.2; 3 * SR as usize]]);
    let keep = q.seq();
    let o = q.run("audio_process", json!({"op": "zero_crossing", "clips": ["clip:30"]}));
    assert!(o["edges"][0]["left"].as_str().unwrap().contains("zero"), "{o}");
    assert_eq!(*q.seq(), *keep);
    assert!(q.refused("audio_process", json!({"op": "zero_crossing", "clips": ["clip:30"], "within": 1.0})).contains("within"));
}
/// Samples are drawn to the sample, or filled in; they stay on the content of the clip.
#[test]
fn samples_are_made_anew() {
    let mut x = tone(437.0, 4.0);
    let clean = x.clone();
    for v in &mut x[60_000..60_030] {
        *v = 0.9;
    }
    let r = rig("samples", &[x]);
    let before = r.seq();
    let heard = r.sound(59_000, 2000);
    let o = r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "60000smp", "to": "60030smp"}));
    assert_eq!((&o["samples"], &o["from_smp"]), (&json!(30), &json!(60_000)));
    let y = r.sound(59_000, 2000);
    // outside of it nothing is another bit
    assert_eq!((&y[..1000], &y[1030..]), (&heard[..1000], &heard[1030..]));
    // inside of it the click is gone: what is left of it is under a fiftieth of what it was
    let gain = heard[500] / clean[59_500];
    let off = |z: &[f32]| (0..30).map(|i| (z[1000 + i] / gain - clean[60_000 + i]).abs()).fold(0.0f32, f32::max);
    // (a straight line from one side to the other would leave more)
    assert!(off(&y) < 0.02 * off(&heard), "{} of {}", off(&y), off(&heard));
    assert_eq!(r.seq().clip(30).unwrap().afx.len(), 1);
    // given values are there to the last bit, on one side when that is asked for
    let want: Vec<f32> = (0..8).map(|i| if i % 2 == 0 { 0.5 } else { -0.25 }).collect();
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "70001smp", "samples": want}));
    let z = r.sound(70_000, 12);
    for i in 0..8 {
        assert!((z[1 + i] / gain - want[i]).abs() < 1e-5, "{i}: {} not {}", z[1 + i] / gain, want[i]);
    }
    assert!((z[0] / gain - clean[70_000]).abs() < 1e-5 && (z[9] / gain - clean[70_009]).abs() < 1e-5);
    assert_eq!(r.seq().clip(30).unwrap().afx.len(), 1, "in the same effect");
    // trimmed and moved: they go with the content
    r.run("trim", json!({"op": "resize", "clip": "clip:30", "edge": "head", "delta": "1"}));
    r.run("edit", json!({"op": "move", "clips": ["clip:30"], "dt": "2"}));
    assert_eq!(r.sound(70_000 + 2 * SR as i64, 12), z);
    for _ in 0..4 {
        r.app.engine.doc.undo();
    }
    assert_eq!(*r.seq(), *before);
    // drawn again in the same place: the old ones are gone
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "70001smp", "samples": want}));
    r.run("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "70000smp", "samples": vec![0.1; 10]}));
    let edits = pn_model::samples::from_text(r.seq().clip(30).unwrap().afx[0].params.text("edits"));
    assert_eq!(edits.len(), 1);
    // (of one side alone: repaired_samples)
    // what cannot be says why
    assert!(r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "1", "to": "2"})).contains("at once"));
    assert!(r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "1", "to": "1.05"})).contains("20 ms"));
    assert!(r.refused("audio_process", json!({"op": "repair_samples", "clips": ["clip:30"], "from": "9", "to": "9.01"})).contains("not inside"));
}
