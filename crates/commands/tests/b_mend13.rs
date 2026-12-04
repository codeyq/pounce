//! What is mended after judge twelve in the second place .
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::json;

// ------------------------------------------------------------------ exchange
/// A turnover, with all that lies beside it, goes into a folder that is not there yet; so does what lies beside it.
#[test]
fn a_turnover_makes_its_folder() {
    let Some(k) = film("m13-folder") else { return };
    k.ok("place", json!({"source": {"media": "media:1", "in": "0f", "duration": "50f"}, "mode": "append"}));
    for (n, more) in [("in", json!({})), ("beside", json!({"embed": false})), ("sound", json!({"reference": "sound"}))] {
        let path = k.dir.join(n).join("not there/yet/Reel.aaf");
        let mut a = json!({"op": "export", "format": "daw", "path": path});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        // asked what it would do, it makes nothing
        a["dry_run"] = json!(true);
        k.ok("interchange", a.clone());
        assert!(!k.dir.join(n).exists());
        a["dry_run"] = json!(false);
        let o = k.ok("interchange", a);
        for f in o["files"].as_array().unwrap() {
            assert!(std::path::Path::new(f.as_str().unwrap()).is_file(), "{n}: {f}");
        }
        let names: Vec<String> = std::fs::read_dir(path.parent().unwrap()).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(names.iter().any(|x| x == "Reel Media"), n == "beside", "{names:?}");
    }
    // a folder that cannot be made is an error that names it
    std::fs::write(k.dir.join("file"), "x").unwrap();
    let e = k.no("interchange", json!({"op": "export", "format": "daw", "path": k.dir.join("file/Reel.aaf")}));
    println!("{e}");
}
/// The name that is given to an AAF that is imported; markers count.
#[test]
fn an_aaf_is_called_as_it_was_asked() {
    let Some(k) = film("m13-name") else { return };
    k.ok("marker", json!({"op": "add", "at": "30f", "name": "Here", "note": "look"}));
    let x = k.dir.join("x.aaf");
    k.ok("interchange", json!({"op": "export", "path": x}));
    let b = empty("m13-name-back");
    let o = b.ok("interchange", json!({"op": "import", "path": x, "name": "Reel 3"}));
    let id: Id = o["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse().unwrap();
    assert_eq!((b.p().seq(id).unwrap().name.as_str(), o["markers"].as_u64()), ("Reel 3", Some(1)));
    let o = b.ok("interchange", json!({"op": "import", "path": x}));
    let id: Id = o["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse().unwrap();
    assert_eq!(b.p().seq(id).unwrap().name, "Cut");
}
// ------------------------------------------------------------------ turnovers
const RATE: u32 = 48_000;
/// Sound that is nowhere like itself.
fn wave(path: &std::path::Path, channels: u32, secs: u32, seed: u32) {
    let mut x = seed | 1;
    let mut low = vec![0f32; channels as usize];
    let mut v = vec![];
    for _ in 0..RATE * secs {
        for l in low.iter_mut() {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            *l += ((x as f32 / u32::MAX as f32) * 2.0 - 1.0 - *l) * 0.1;
            v.push(*l * 0.8);
        }
    }
    pn_audio::offline::write_wav(path, RATE, channels, 24, &v).unwrap();
}
fn mix(k: &Kit, seq: Id, secs: f64) -> Vec<f32> {
    let p = k.p();
    let mut m = pn_audio::OfflineMix::new(&p, &p.seq(seq).unwrap().clone(), RATE, k.app.engine.sound.assets.clone());
    let mut out = vec![0f32; (secs * RATE as f64) as usize * 2];
    for (i, b) in out.chunks_mut(8192 * 2).enumerate() {
        m.render(i as i64 * 8192, b).unwrap();
    }
    out
}
/// Whatever is turned over as it is played (routed, faster, backwards, ramped, a compound clip, a tone) begins where it is heard, with what is played under its dissolves
/// and handles beside: the whole of it sounds as the timeline does, also where no handles were asked for, where a recording ends under a dissolve and right at the beginning.
#[test]
fn what_is_played_has_handles() {
    let mut bad = vec![];
    for (rate, handles) in [(FrameRate::new(25, 1), "1s"), (FrameRate::new(25, 1), "0s"), (FrameRate::new(30000, 1001), "0s"), (FrameRate::new(30000, 1001), "3s")] {
        let k = empty(&format!("m13-handles-{}-{handles}", rate.num));
        let (a, b) = (k.dir.join("a.wav"), k.dir.join("b.wav"));
        wave(&a, 2, 12, 3);
        wave(&b, 1, 12, 4);
        let ids: Vec<Id> = k.ok("media_import", json!({"paths": [a, b]}))["imported"].as_array().unwrap().iter().map(|x| x["id"].as_str().unwrap()[6..].parse().unwrap()).collect();
        let f = |n: i64| rate.from_frame(n);
        let mut p = Project::clone(&k.p());
        let base = |m: usize, at: i64, len: i64, src: i64| Clip { media: ids[m], start: f(at), dur: f(at + len) - f(at), src_in: f(src), ..Default::default() };
        let inner = {
            let c = std::sync::Arc::new(Clip { id: p.new_id(), ..base(1, 0, 200, 20) });
            let t = std::sync::Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![c], ..Default::default() });
            p.add_sequence(Sequence { name: "Inside".into(), rate, width: 320, height: 180, sample_rate: RATE, audio: vec![t], ..Default::default() })
        };
        let kinds: Vec<(&str, Clip)> = vec![
            ("routed, at the beginning", Clip { channel_mode: 1, ..base(0, 0, 40, 5) }),
            ("plain", base(0, 40, 40, 100)),
            ("turned", Clip { channel_order: vec![2, 1], ..base(0, 80, 40, 30) }),
            ("faster", Clip { speed: 1.5, ..base(1, 120, 40, 60) }),
            ("backwards", Clip { reverse: true, ..base(0, 160, 40, 70) }),
            ("a compound clip", Clip { kind: ClipKind::Compound, media: 0, sequence: inner, ..base(0, 200, 40, 30) }),
            ("ramped", Clip { remap: vec![RemapPoint { t: Time::ZERO, src: f(40), ..Default::default() }, RemapPoint { t: f(40), src: f(120), ..Default::default() }], ..base(1, 240, 40, 40) }),
            // (its recording is at its end under the dissolve)
            ("the end of a recording", Clip { channel_mode: 2, src_in: Time::SECOND * 12 - (f(320) - f(280)), ..base(0, 280, 40, 0) }),
            ("behind it", Clip { channel_mode: 1, ..base(0, 320, 40, 10) }),
        ];
        let names: Vec<&str> = kinds.iter().map(|k| k.0).collect();
        let n = kinds.len() as i64;
        let clips: Vec<ClipRef> = kinds
            .into_iter()
            .enumerate()
            .map(|(i, (_, mut c))| {
                c.id = p.new_id();
                if i > 0 {
                    c.head = Some(Transition { kind: "audio_fade".into(), dur: f(12), align: 0.5, ..Default::default() });
                }
                std::sync::Arc::new(c)
            })
            .collect();
        let t = std::sync::Arc::new(Track { id: p.new_id(), name: "A".into(), kind: TrackKind::Audio, clips, ..Default::default() });
        let seq = p.add_sequence(Sequence { name: "Reel".into(), rate, width: 320, height: 180, sample_rate: RATE, audio: vec![t], ..Default::default() });
        p.active_sequence = seq;
        k.app.engine.doc.reset(p);
        assert!(pn_model::validate::validate(&k.p()).is_empty(), "{:?}", pn_model::validate::validate(&k.p()));
        let path = k.dir.join("Reel.aaf");
        let o = k.ok("interchange", json!({"op": "export", "format": "daw", "path": path, "handles": handles}));
        assert!(!o["warnings"].to_string().contains("reach beyond"), "{o}");
        let b = empty(&format!("m13-handles-back-{}-{handles}", rate.num));
        let o = b.ok("interchange", json!({"op": "import", "path": path, "extract": b.dir.join("x")}));
        let id: Id = o["timelines"][0].as_str().unwrap().split(':').nth(1).unwrap().parse().unwrap();
        let end = f(40 * n).secs();
        let (want, got) = (mix(&k, seq, end), mix(&b, id, end));
        for (i, name) in names.iter().enumerate() {
            let at = |n: i64| ((f(n).secs() * RATE as f64) as usize * 2).min(want.len());
            // what stands still, and each dissolve
            for (what, lo, hi) in [("still", at(i as i64 * 40 + 8), at(i as i64 * 40 + 32)), ("under the dissolve", at(i as i64 * 40 + if i > 0 { -8 } else { 1 }), at(i as i64 * 40 + 8))] {
                let d = want[lo..hi].iter().zip(&got[lo..hi]).map(|(a, b)| (a - b).abs()).fold(0f32, f32::max);
                let l = want[lo..hi].iter().fold(0f32, |m, v| m.max(v.abs()));
                let x = 20.0 * (d / l).max(1e-9).log10();
                assert!(l > 0.05, "{name} is silent");
                // (a speed that changes is stretched anew from wherever it is begun)
                if x > -50.0 {
                    bad.push(format!("{}/{} handles {handles} {name}, {what}: {x:.1} dB", rate.num, rate.den))
                }
            }
        }
        // and there are handles, as many as were asked for and as there is material
        let s = b.p().seq(id).unwrap().clone();
        let want = if handles == "0s" { 0.2 } else { handles[..1].parse::<f64>().unwrap() - 0.05 };
        for (c, name) in s.audio[0].clips.iter().zip(&names).filter(|x| ["turned", "faster", "backwards"].contains(x.1)) {
            let all = b.p().media[&c.media].info.duration;
            let have = if *name == "turned" && handles == "3s" { f(30).secs() - 0.05 } else if *name == "faster" && handles == "3s" { f(60).secs() / 1.5 - 0.05 } else { want };
            assert!(c.src_in.secs() >= have.min(want) && (all - c.src_in - c.dur).secs() >= if *name == "backwards" { want.min(f(70).secs() - 0.05) } else { want }, "{name} handles {handles}: {} {} {}", c.src_in.secs(), c.dur.secs(), all.secs());
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
// ------------------------------------------------------------------ what whoever wrote the manual found
/// What is in an animation and is not drawn is said as it is imported.
#[test]
fn an_animation_says_what_is_not_drawn() {
    let k = empty("m13-lottie");
    let layer = |more: &str| format!(r#"{{"ty":4,"ip":0,"op":25,"st":0,"ks":{{}},"shapes":[]{more}}}"#);
    let file = |name: &str, more: &str| {
        let f = k.dir.join(name);
        std::fs::write(&f, format!(r#"{{"v":"5.7.0","fr":25,"ip":0,"op":25,"w":100,"h":80,"layers":[{}]}}"#, layer(more))).unwrap();
        f
    };
    let (a, b) = (file("fx.json", r#","ef":[{"ty":5,"nm":"Glow"}]"#), file("plain.json", ""));
    let o = k.ok("media_import", json!({"paths": [a]}));
    assert!(o["notes"].as_array().is_some_and(|n| n.iter().any(|t| t == "fx.json: not drawn: effects")), "{o}");
    let o = k.ok("media_import", json!({"paths": [b]}));
    assert!(o["notes"].is_null(), "{o}");
}
/// A title in a font that may not be used in the project is told by check as by the spelling: of the whole text, of a part of it, of a track of captions.
#[test]
fn fonts_that_may_not_be_used_are_told() {
    let k = empty("m13-fonts");
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let t = k.ok("title", json!({"op": "add", "text": "Words of it", "at": "0f", "dur": "20f", "values": {"font": "Menlo"}}))["clip"].clone();
    let told = |k: &Kit| -> Vec<String> {
        let o = k.ok("title", json!({"op": "check"}));
        o["problems"].as_array().unwrap().iter().filter(|p| p["kind"] == "font_not_allowed").map(|p| format!("{} {}", p["clip"].as_str().unwrap(), p["text"].as_str().unwrap().split('\'').nth(1).unwrap())).collect()
    };
    let id = t.as_str().unwrap().to_string();
    assert!(told(&k).is_empty(), "none is named: all may be used");
    k.ok("title", json!({"op": "font_set", "fonts": ["Helvetica"], "allowed": true}));
    assert_eq!(told(&k), [format!("{id} Menlo")]);
    k.ok("title", json!({"op": "style", "clips": [id], "find": "it", "values": {"font": "Courier"}}));
    assert_eq!(told(&k), [format!("{id} Courier"), format!("{id} Menlo")]);
    k.ok("title", json!({"op": "font_set", "fonts": ["menlo"], "allowed": true}));
    assert_eq!(told(&k), [format!("{id} Courier")]);
    // the same that the spelling says
    let o = k.ok("qc", json!({"op": "spelling"}));
    assert!(o["fonts"].as_array().unwrap().iter().any(|f| f["font"] == "Courier"), "{o}");
}
/// A node that is not there is not kept, and what there is is named; what is kept of one that is gone can be let go of.
#[test]
fn a_node_that_is_not_there_is_not_kept() {
    let Some(k) = film("m13-node") else { return };
    let s = k.p().active().unwrap().clone();
    let graded = s.video[0].clips[0].id;
    let bare = s.video[0].clips[1].id;
    std::fs::create_dir_all(k.dir.join("kept")).unwrap();
    let was = k.ok("cache", json!({"op": "status"}));
    k.ok("cache", json!({"op": "set", "mode": "off", "folder": k.dir.join("kept")}));
    let e = k.no("cache", json!({"op": "keep", "of": [format!("node:{bare}/1")]}));
    assert!(e.contains("no grade"), "{e}");
    let n = k.ok("grade_node", json!({"op": "add", "clip": format!("clip:{graded}")}))["node"].as_u64().unwrap();
    let o = k.ok("cache", json!({"op": "keep", "of": [format!("node:{graded}/{n}")]}));
    assert!(o["parts"].as_array().unwrap().iter().any(|p| p == &json!(format!("node:{graded}/{n}"))), "{o}");
    assert!(o["parts"].as_array().unwrap().iter().all(|p| !p.as_str().unwrap().ends_with("/0")), "{o}");
    k.ok("grade_node", json!({"op": "remove", "clip": format!("clip:{graded}"), "node": n}));
    let e = k.no("cache", json!({"op": "keep", "of": [format!("node:{graded}/{n}")]}));
    assert!(e.contains(&format!("no node {n}")), "{e}");
    let o = k.ok("cache", json!({"op": "let_go", "of": [format!("node:{graded}/{n}")]}));
    assert!(o["parts"].as_array().unwrap().is_empty(), "{o}");
    let e = k.no("cache", json!({"op": "let_go", "of": [format!("node:{graded}/{n}")]}));
    assert!(e.contains(&format!("no node {n}")), "{e}");
    k.ok("cache", json!({"op": "set", "folder": "", "mode": was["mode"].as_str().unwrap_or("smart")}));
}
/// Sound of more than two channels is asked for in what cannot have it: refused before anything is made, in words that say what can.
#[test]
fn more_than_two_channels_are_a_wav_file() {
    let Some(k) = film("m13-opus") else { return };
    k.ok("track", json!({"op": "set", "track": "master", "values": {"format": "5.1"}}));
    for (codec, audio, ext) in [("vp9", "opus", "webm"), ("vp9", "opus", "mkv"), ("av1", "opus", "mp4"), ("vp9", "aac", "mp4")] {
        let f = k.dir.join(format!("no.{ext}"));
        let e = k.no("render", json!({"op": "add", "path": f, "settings": {"codec": codec, "audio": audio, "audio_channels": 6, "sample_rate": 48000}}));
        assert!(e.contains("5.1 is written as a WAV file"), "{e}");
        assert!(!f.exists());
    }
}
/// The folders that are watched are listed with what is there and waits, and why; what came waits no more.
#[test]
fn what_waits_is_listed() {
    let k = empty("m13-waits");
    let d = k.dir.join("in");
    std::fs::create_dir_all(&d).unwrap();
    let o = k.ok("media_import", json!({"watch": d}));
    assert!(o["watched"][0]["waiting"].is_null(), "{o}");
    wave(&k.dir.join("whole.wav"), 1, 1, 5);
    let whole = std::fs::read(k.dir.join("whole.wav")).unwrap();
    std::fs::write(d.join("half.wav"), &whole[..whole.len() / 2]).unwrap();
    std::fs::write(d.join("whole.wav"), &whole).unwrap();
    let t = std::time::Instant::now();
    pn_gpu::autorelease(|| pn_engine::watched::poll(&k.app.engine, t, std::time::Duration::from_secs(2)));
    let listed = |k: &Kit| -> Vec<(String, String)> {
        let o = k.ok("media_import", json!({"watch": d}));
        let w = &o["watched"][0];
        let l = w["waits"].as_array().cloned().unwrap_or_default();
        assert_eq!(w["waiting"].as_u64().unwrap_or(0) as usize, l.len(), "{o}");
        l.iter().map(|x| (file_name(x["path"].as_str().unwrap()).to_string(), x["why"].as_str().unwrap().to_string())).collect()
    };
    assert_eq!(listed(&k).iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["half.wav", "whole.wav"]);
    pn_gpu::autorelease(|| pn_engine::watched::poll(&k.app.engine, t + std::time::Duration::from_secs(5), std::time::Duration::from_secs(2)));
    assert_eq!(listed(&k), [("half.wav".to_string(), "incomplete".to_string())]);
    k.ok("media_import", json!({"watch": d, "stop": true}));
}
