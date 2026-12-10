//! Versions of a timeline in another shape or length: pictures cover the frame, windows stay on what they cover, the framing stays when the master changes, and nobody is cut off in the middle
//! of a sentence.
mod common;
use common::*;
use pn_base::*;
use pn_model::{Keyframe, MediaInfo, MediaItem, Sequence, VideoStream, schemas};
use serde_json::{Value, json};

/// A still of one colour, as wide and as high as that.
fn still(k: &Kit, name: &str, w: u32, h: u32) -> String {
    let f = k.dir.join(format!("{name}.png"));
    pn_media::save_image(&f, &pn_media::Image { w, h, px: vec![[0.5, 0.5, 0.5, 1.0]; (w * h) as usize], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
fn seq(k: &Kit, o: &Value) -> std::sync::Arc<Sequence> {
    let id: Id = o["timeline"].as_str().unwrap()[9..].parse().unwrap();
    k.p().seq(id).unwrap().clone()
}
/// Lightness of a frame of a timeline, row by row.
fn frame(k: &Kit, tl: &str, at: &str) -> (usize, usize, Vec<f32>) {
    let f = k.dir.join(format!("{}-{}.png", tl.replace(':', ""), at));
    k.ok("frame_save", json!({"op": "frame", "timeline": tl, "at": [at], "path": f, "overwrite": true}));
    let i = pn_media::load_image(&f).unwrap();
    (i.w as usize, i.h as usize, i.px.iter().map(|p| p[1]).collect())
}
/// Middle and half size of what is darker than the rest, in pixels.
fn dark((w, h, px): &(usize, usize, Vec<f32>)) -> [f64; 4] {
    let all = px.iter().fold(0f32, |a, v| a.max(*v));
    let at: Vec<(usize, usize)> = (0..w * h).filter(|i| px[*i] < all * 0.5).map(|i| (i % w, i / w)).collect();
    assert!(!at.is_empty(), "nothing is darker");
    let ends = |f: &dyn Fn(&(usize, usize)) -> usize| (at.iter().map(f).min().unwrap() as f64, at.iter().map(f).max().unwrap() as f64 + 1.0);
    let ((x0, x1), (y0, y1)) = (ends(&|q| q.0), ends(&|q| q.1));
    [(x0 + x1) / 2.0, (y0 + y1) / 2.0, (x1 - x0) / 2.0, (y1 - y0) / 2.0]
}

/// What was recorded upright and shown in part in a wide film is all there in an upright one, and nothing of the frame is empty.
#[test]
fn what_covers_the_frame_covers_it_in_another_shape() {
    let k = empty("variant-covers");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720]}));
    let (tall, wide) = (still(&k, "tall", 900, 1600), still(&k, "wide", 1600, 900));
    // (a part of it, moved as reframing does; one that is closer and beside the middle; one small in a corner)
    for (m, v) in [(&tall, json!({"fit": "fill", "position": [0, 300]})), (&wide, json!({"zoom": 1.5, "position": [300, 100]})), (&wide, json!({"zoom": 0.3, "position": [400, -200]}))] {
        let c = k.ok("place", json!({"source": {"media": m, "duration": "50f"}, "mode": "append"}))["video"][0].clone();
        k.ok("param_set", json!({"target": c, "values": v}));
    }
    for (shape, room) in [("9:16", 0.0f32), ("1:1", 0.0), ("4:5", 0.0)] {
        let o = k.ok("variant", json!({"op": "create", "shape": shape, "reframe": false}));
        let s = seq(&k, &o);
        for (n, at) in [(0, "1"), (1, "3")] {
            let (w, h, px) = frame(&k, o["timeline"].as_str().unwrap(), at);
            let least = px.iter().fold(1f32, |a, v| a.min(*v));
            assert!(least > 0.1 + room, "{shape} {w}x{h}, picture {n}: some of it is empty ({least}): {:?}", s.video[0].clips[n].video);
        }
        // what was in the corner is there
        let (w, h, px) = frame(&k, o["timeline"].as_str().unwrap(), "5");
        let lit: Vec<usize> = (0..w * h).filter(|i| px[*i] > 0.1).collect();
        let mid = [lit.iter().map(|i| i % w).sum::<usize>() as f64 / lit.len() as f64 / w as f64, lit.iter().map(|i| i / w).sum::<usize>() as f64 / lit.len() as f64 / h as f64];
        assert!(lit.len() < w * h / 2 && mid[0] > 0.6 && mid[1] < 0.4, "{shape}: the small one is at {mid:?}")
    }
}
/// A window lies on the same part of the picture and has the same form; what moves the picture moves it as well.
#[test]
fn windows_stay_on_the_picture() {
    let k = empty("variant-windows");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720]}));
    let m = still(&k, "wide", 1600, 900);
    let c = k.ok("place", json!({"source": {"media": m, "duration": "100f"}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    k.ok("grade_node", json!({"op": "window_add", "clip": c, "node": 1, "shape": "circle", "values": {"center": [0.56, 0.4], "size": [0.08, 0.08 * 1280.0 / 720.0], "softness": [0, 0, 0, 0]}}));
    k.ok("param_set", json!({"target": format!("node:{}/1", &c[5..]), "values": {"exposure": -4}}));
    let was = dark(&frame(&k, &format!("timeline:{}", k.p().active_sequence), "1"));
    assert!((was[2] - was[3]).abs() < 4.0 && (was[0] - 716.8).abs() < 4.0, "{was:?}");
    for (shape, by) in [("9:16", 1280.0 / 720.0), ("1:1", 1.0)] {
        let o = k.ok("variant", json!({"op": "create", "shape": shape, "reframe": false}));
        let s = seq(&k, &o);
        let tl = o["timeline"].as_str().unwrap();
        let (w, h) = (s.width as f64, s.height as f64);
        let want = [w / 2.0 + (was[0] - 640.0) * by, h / 2.0 + (was[1] - 360.0) * by, was[2] * by, was[3] * by];
        let near = |got: [f64; 4], want: [f64; 4]| (0..4).all(|i| (got[i] - want[i]).abs() < 5.0);
        let got = dark(&frame(&k, tl, "1"));
        assert!(near(got, want), "{shape}: it is {got:?}, and should be {want:?}");
        // the picture is put elsewhere and moves on: so does the window
        let id = s.video[0].clips[0].id;
        k.app.engine.doc.edit("Frame it", "", |p| {
            let before = p.clone();
            let c = p.clip_mut(s.id, id)?;
            c.video.set_keys(schemas::clip_video(), "position", vec![Keyframe::vec(Time::ZERO, [-60.0, 0.0, 0.0, 0.0]), Keyframe::vec(Time::SECOND * 2, [40.0, 0.0, 0.0, 0.0])])?;
            pn_model::edit::along(&before, &s.video[0].clips[0], c, &s);
            Ok(())
        }).unwrap();
        for (at, dx) in [("0", -60.0), ("1", -10.0), ("3", 40.0)] {
            let (got, want) = (dark(&frame(&k, tl, at)), [want[0] + dx, want[1], want[2], want[3]]);
            assert!(near(got, want), "{shape} at {at} s: it is {got:?}, and should be {want:?}")
        }
    }
}
/// What reframing found stays when the master changes, whether the picture stands still there or moves; and what the master moves itself is not reframed.
#[test]
fn the_framing_stays_when_the_master_changes() {
    let k = empty("variant-framing");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720]}));
    let mut clip = Id::default();
    k.app.engine.doc.edit("Media", "", |p| {
        let v = VideoStream { width: 1920, height: 1080, rate: FrameRate::new(25, 1), frames: 250, duration: Time::SECOND * 10, ..Default::default() };
        let m = p.add_media(MediaItem { name: "m.mov".into(), path: "/nowhere/m.mov".into(), info: MediaInfo { duration: Time::SECOND * 10, video: vec![v], ..Default::default() }, ..Default::default() });
        clip = m;
        Ok(())
    }).unwrap();
    let c = k.ok("place", json!({"source": {"media": format!("media:{clip}"), "in": 1, "out": 5}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    let o = k.ok("variant", json!({"op": "create", "shape": "9:16", "reframe": false}));
    let s = seq(&k, &o);
    let id = s.video[0].clips[0].id;
    // as reframing leaves it: somebody sits at the left all the time
    k.app.engine.doc.edit("Reframe", "", |p| {
        let c = p.clip_mut(s.id, id)?;
        c.video.set(schemas::clip_video(), "position", [310.0, 0.0, 0.0, 0.0], None)?;
        let c = std::sync::Arc::new(c.clone());
        let v = std::sync::Arc::make_mut(&mut p.story).variants.get_mut(&s.id).unwrap();
        v.reframe = true;
        v.made.values_mut().filter(|x| x.id == id).for_each(|x| *x = c.clone());
        Ok(())
    }).unwrap();
    k.ok("param_set", json!({"target": c, "values": {"opacity": 60}}));
    let o = k.ok("variant", json!({"op": "update", "timeline": "Master"}));
    let now = k.p().seq(s.id).unwrap().video[0].clips[0].clone();
    let v = |id: &str| now.video.value(schemas::clip_video(), id, Time::ZERO);
    assert_eq!((v("position")[0], v("opacity")[0]), (310.0, 60.0), "{o}");
    assert!(o["updated"][0]["kept_by_hand"].is_null(), "{o}");
}
/// A shorter version: a narration goes on to the end of a sentence with what is read of it; where the subtitles are of the pictures, sentences go whole or stay whole.
#[test]
fn nobody_is_cut_off_in_a_shorter_version() {
    let k = empty("variant-said");
    k.ok("timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720], "audio_tracks": 2}));
    for i in 0..10 {
        k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4", "name": format!("S{i}")}, "mode": "append"}));
    }
    let wav = k.dir.join("voice.wav");
    let s: Vec<f32> = (0..40 * 48_000).flat_map(|n| [(n as f32 * 0.03).sin() * 0.1; 2]).collect();
    pn_audio::offline::write_wav(&wav, 48_000, 2, 16, &s).unwrap();
    let m = k.ok("media_import", json!({"paths": [wav]}))["imported"][0]["id"].as_str().unwrap().to_string();
    for t in ["A1", "A2"] {
        k.ok("place", json!({"source": {"media": m, "in": 0, "out": if t == "A1" { 33 } else { 40 }}, "mode": "overwrite", "track": t, "at": if t == "A1" { 2 } else { 0 }}));
    }
    // sentences of three seconds, a second between them: over cuts, and not where the pictures are
    k.ok("subtitle", json!({"op": "add_many", "items": (0..8).map(|i| json!({"text": format!("Sentence {i}"), "start": 2.5 + 4.0 * i as f64, "end": 5.5 + 4.0 * i as f64})).collect::<Vec<_>>()}));
    let short = |name: &str| {
        let o = k.ok("variant", json!({"op": "create", "secs": 20, "name": name}));
        let s = seq(&k, &o);
        (o, s)
    };
    // who speaks is not known: the sound goes on as music does
    let (o, s) = short("Music");
    assert!(s.duration().secs() <= 20.0 && s.audio[0].clips[0].end() == s.duration(), "{o}");
    // music ducks under it: it is spoken
    k.ok("param_set", json!({"target": "track:A2", "values": {"duck_on": true, "duck_source": "A1"}}));
    let (o, s) = short("Narration");
    let (end, voice, music) = (s.duration().secs(), &s.audio[0].clips[0], &s.audio[1].clips[0]);
    let read: Vec<(f64, f64)> = s.subs[0].clips.iter().map(|c| (c.start.secs(), c.end().secs())).collect();
    assert_eq!(read, (0..8).map(|i| (2.5 + 4.0 * i as f64, 5.5 + 4.0 * i as f64)).filter(|x| x.1 <= end).map(|x| { let f = |v: f64| (v * 25.0).round() / 25.0; (f(x.0), f(x.1)) }).collect::<Vec<_>>(), "{o}");
    let last = read.last().unwrap().1;
    assert!(read.len() >= 3 && voice.end().secs() >= last && voice.end().secs() <= last + 0.4 && music.end() == s.duration(), "it ends at {} of {end}, the last sentence at {last}", voice.end().secs());
    assert!(o["notes"].to_string().contains("ends with a sentence"), "{o}");
    assert!(pn_model::validate::validate(&k.p()).is_empty());
    // the sound is of the pictures: a sentence is there as long as it was, or not at all
    k.ok("edit", json!({"op": "delete", "clips": ["track:A1"]}));
    k.ok("subtitle", json!({"op": "clear"}));
    k.ok("subtitle", json!({"op": "add_many", "items": (0..5).map(|i| json!({"text": format!("Sentence {i}"), "start": 1.0 + 8.0 * i as f64, "end": 7.0 + 8.0 * i as f64})).collect::<Vec<_>>()}));
    let (o, s) = short("Dialogue");
    let long: Vec<f64> = s.subs[0].clips.iter().map(|c| c.dur.secs()).collect();
    assert!(!long.is_empty() && long.iter().all(|d| (d - 6.0).abs() < 0.05), "{long:?} {o}");
    assert!(s.duration().secs() <= 20.0 && s.duration().secs() > 8.0, "{o}")
}
