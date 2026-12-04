//! Previews for readers that pay for what they see: strips inside of a budget of tokens, small movies inside of a budget of bytes.
use pn_base::*;
use pn_commands::{App, Ctx, Out};
use pn_engine::Engine;
use pn_vision::frames::{View, Want, grab};
use serde_json::{Value, json};
use std::sync::Arc;

fn film() -> Arc<App> {
    let app = App::new(Engine::new());
    let c = |t: &str, a: Value| app.call(&Ctx::none(), t, a).unwrap();
    c("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    for g in ["countdown", "grid", "smpte_bars"] {
        c("place", json!({"source": {"kind": "generator", "generator": g, "duration": "4"}, "mode": "append"}));
    }
    app
}
fn call(app: &Arc<App>, a: Value) -> Result<Out> {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "frame_get", a))
}
#[test]
fn strips_cost_what_was_said() {
    let app = film();
    for budget in [200, 600, 1200, 3000] {
        let o = call(&app, json!({"op": "clip", "from": "0", "to": "12", "max_tokens": budget})).unwrap();
        let (w, h) = (o.json["size"][0].as_u64().unwrap(), o.json["size"][1].as_u64().unwrap());
        assert!((w * h).div_ceil(750) <= budget + 10 && o.json["tokens_estimate"].as_u64().unwrap() <= budget + 10, "{}", o.json);
        assert_eq!(o.json["at"].as_array().unwrap().len() as u64, o.json["frames"].as_u64().unwrap());
        assert!(o.images.len() == 1 && o.images[0].mime == "image/jpeg");
        // every frame is of its part of the range, in order
        let at: Vec<&str> = o.json["at"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
        assert!(at.windows(2).all(|w| w[0] < w[1]) && at[0] >= "00:00:00:00" && *at.last().unwrap() < "00:00:12:00", "{at:?}");
    }
    let e = |a: Value| format!("{:#}", call(&app, a).err().unwrap());
    assert!(e(json!({"op": "clip", "from": "5", "to": "5"})).contains("empty"));
    assert!(e(json!({"op": "clip", "ids": ["media:9"]})).contains("no media:9"));
}
/// The encoder is not to be had in this run (its lock is sealed, or the lid is closed): nothing is said about it.
fn no_turn(e: &str) -> bool {
    let none = e.contains("POUNCE_ENCODER_LOCK") || e.contains("the lid is closed");
    if none {
        pn_base::skips::missing("a turn on the encoder")
    }
    none
}
#[test]
fn a_movie_is_of_its_range_and_inside_of_its_budget() {
    let app = film();
    let o = match call(&app, json!({"op": "clip", "as": "video", "from": "2", "to": "6", "max_bytes": 150_000, "embed": true})) {
        Err(e) if no_turn(&format!("{e:#}")) => return app.engine.shutdown(true),
        o => o.unwrap(),
    };
    let j = &o.json;
    let path = std::path::PathBuf::from(j["path"].as_str().unwrap());
    let n = std::fs::metadata(&path).unwrap().len();
    assert!(n <= 150_000 && j["bytes"].as_u64() == Some(n) && o.images[0].mime == "video/mp4" && o.images[0].bytes.len() as u64 == n, "{j}");
    let i = pn_media::probe(&path).unwrap();
    let v = &i.video[0];
    assert_eq!((v.width, v.height), (640, 360));
    assert!((v.duration.secs() - 4.0).abs() < 0.1 && (v.rate.fps() - 12.5).abs() < 0.01 && v.frames == 50, "{v:?}");
    // the burnt-in timecode is the timeline's
    let src = pn_media::open_video(&path, 0, Default::default()).unwrap();
    let p = grab(&src, 0, &Want::picture(1280, View::Display(pn_color::space("rec709")))).unwrap().picture.unwrap();
    let text: String = pn_vision::apple::text(&p, &["en-US"], true, None).unwrap().into_iter().map(|t| t.text).collect::<Vec<_>>().join(" ");
    println!("{n} bytes, reads: {text}");
    // the reader of text puts spaces and its own signs between digits
    let digits: String = text.chars().filter(char::is_ascii_digit).collect();
    assert!(digits.contains("000002"), "{text}");
    let e = format!("{:#}", call(&app, json!({"op": "clip", "as": "video", "from": "0", "to": "500"})).err().unwrap_or_else(|| anyhow!("accepted")));
    assert!(e.contains("accepted") || e.contains("beyond") || e.contains("too long"), "{e}");
    let _ = std::fs::remove_file(path);
    app.engine.shutdown(true);
}
/// The file itself, of the encoder: the range, the rate, the timecode of every picture that is looked at, the sound at its place, and never more bytes than were
/// allowed, of pictures that do not move as of noise; what does not go into them is refused, and no file is left.
#[test]
#[ignore = "uses the hardware encoder"]
fn the_file_is_the_stretch_with_its_sound() {
    let app = film();
    let d = std::env::temp_dir().join(format!("pn-preview-file-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let c = |t: &str, a: Value| app.call(&Ctx::none(), t, a.clone()).unwrap_or_else(|e| panic!("{t} {a}: {e:#}")).json;
    // a tone from 3 to 4 s of the timeline, and nothing else
    let x: Vec<f32> = (0..12 * 48000).flat_map(|i| { let t = i as f64 / 48000.0; let v = if (3.0..4.0).contains(&t) { (t * 1000.0 * std::f64::consts::TAU).sin() as f32 * 0.5 } else { 0.0 }; [v, v] }).collect();
    pn_audio::offline::write_wav(&d.join("tone.wav"), 48000, 2, 24, &x).unwrap();
    c("media_import", json!({"paths": [d.join("tone.wav")]}));
    c("place", json!({"source": {"media": "tone.wav"}, "mode": "overwrite", "at": "0", "audio_track": "A1"}));
    c("timeline", json!({"op": "settings", "values": {"start_timecode": "01:00:00:00"}}));
    // a timeline of noise, for which no budget is large
    c("timeline", json!({"op": "create", "name": "N", "rate": "50", "size": [640, 360]}));
    c("place", json!({"source": {"kind": "generator", "generator": "noise", "duration": "4"}, "mode": "append"}));
    let previews = cache_dir().join("previews");
    let files = || std::fs::read_dir(&previews).into_iter().flatten().flatten().filter(|e| !e.file_name().to_string_lossy().starts_with('.')).count();
    for (timeline, from, to, most, rate) in [("T", 2.0, 6.0, 400_000u64, 12.5), ("T", 0.52, 3.48, 60_000, 12.5), ("N", 0.0, 2.0, 300_000, 12.5), ("N", 1.0, 4.0, 90_000, 12.5)] {
        c("timeline", json!({"op": "activate", "timeline": timeline}));
        let o = call(&app, json!({"op": "clip", "as": "video", "from": from, "to": to, "max_bytes": most, "embed": true, "width": 480})).unwrap();
        let (j, path) = (&o.json, std::path::PathBuf::from(o.json["path"].as_str().unwrap()));
        let n = std::fs::metadata(&path).unwrap().len();
        println!("{timeline} {from} to {to}: {n} of {most} bytes");
        assert!(n <= most && j["bytes"].as_u64() == Some(n) && o.images[0].mime == "video/mp4" && o.images[0].bytes == std::fs::read(&path).unwrap(), "{j}");
        let i = pn_media::probe(&path).unwrap();
        let v = &i.video[0];
        let frames = f64::ceil((to - from) * rate) as i64;
        assert!((v.width, v.height) == (480, 270) && (v.rate.fps() - rate).abs() < 0.01 && (v.frames - frames).abs() <= 1 && (v.duration.secs() - (to - from)).abs() < 0.1, "{v:?}");
        // the timecode of the timeline, in the pictures
        let src = pn_media::open_video(&path, 0, Default::default()).unwrap();
        let q = app.project().active().unwrap().clone();
        let mut read = 0;
        for k in [0, v.frames / 3, v.frames / 2, v.frames - 1] {
            let p = grab(&src, k, &Want::picture(1280, View::Display(pn_color::space("rec709")))).unwrap().picture.unwrap();
            let text: String = pn_vision::apple::text(&p, &["en-US"], true, None).unwrap().into_iter().map(|t| t.text).collect::<Vec<_>>().join(" ");
            let digits: String = text.chars().filter(char::is_ascii_digit).collect();
            let at = q.rate.snap_down(Time::from_secs(from) + v.rate.from_frame(k));
            let want: String = q.rate.timecode(q.rate.to_frame(q.start_tc) + q.rate.to_frame(at), false).chars().filter(char::is_ascii_digit).collect();
            let near: Vec<String> = (-1..=1i64).map(|e| q.rate.timecode(q.rate.to_frame(q.start_tc) + q.rate.to_frame(at) + e, false).chars().filter(char::is_ascii_digit).collect()).collect();
            // (the reader takes a digit for another now and then)
            if near.iter().any(|w| digits.contains(w.as_str())) {
                read += 1
            } else {
                println!("picture {k}: {want} in '{text}'");
            }
        }
        assert!(timeline == "N" || read >= 3, "{read} of four timecodes are those of their places");
        // the tone, where it is
        if timeline == "T" {
            let a = pn_media::open_audio(&path, 0, 48000).unwrap();
            a.wait_ready(a.frames()).unwrap();
            let ch = a.channels() as usize;
            let mut x = vec![0f32; a.frames() as usize * ch];
            a.read(0, &mut x);
            let level = |s: f64, e: f64| -> f32 { let (s, e) = ((s * 48000.0) as usize * ch, (e * 48000.0) as usize * ch); let y = &x[s.min(x.len())..e.min(x.len())]; (y.iter().map(|v| v * v).sum::<f32>() / y.len().max(1) as f32).sqrt() };
            let (on, off) = (level(3.1 - from, 3.4 - from), level(0.1, 2.9 - from));
            assert!(on > 0.2 && off < on / 50.0 && (a.frames() as f64 / 48000.0 - (to - from)).abs() < 0.1, "{on} {off}");
        } else {
            assert!(!i.has_audio(), "{i:?}");
        }
        let _ = std::fs::remove_file(path);
    }
    // what does not go into it
    let before = files();
    let e = format!("{:#}", call(&app, json!({"op": "clip", "as": "video", "from": 0, "to": 4, "max_bytes": 50_000, "width": 1920})).err().unwrap_or_else(|| anyhow!("accepted")));
    assert!(e.contains("shorter stretch"), "{e}");
    assert_eq!(files(), before, "what was refused is gone");
    app.engine.shutdown(true);
    let _ = std::fs::remove_dir_all(d);
}
