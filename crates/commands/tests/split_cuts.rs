//! Clips are divided where the scenes of their media change, however they play it. Nothing here needs the hardware encoder.
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const SCENE: i64 = 20;
/// Four scenes of twenty pictures; None without ffmpeg.
fn movie() -> Option<PathBuf> {
    // (two tests want it, and it is made once)
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/media/fixtures");
    std::fs::create_dir_all(&d).unwrap();
    let d = d.canonicalize().unwrap();
    set_cache_dir(Some(d.join("cache")));
    let p = d.join("four-scenes.mp4");
    if !p.exists() {
        let tmp = d.join(format!("tmp{}-four-scenes.mp4", std::process::id()));
        let mut c = Command::new("ffmpeg");
        c.args(["-v", "error", "-y"]);
        for src in ["testsrc=size=320x180:rate=25", "smptebars=size=320x180:rate=25", "mandelbrot=size=320x180:rate=25", "color=c=darkgreen:size=320x180:rate=25"] {
            c.args(["-f", "lavfi", "-t", "0.8", "-i", src]);
        }
        let ok = c
            .args(["-filter_complex", "[0:v][1:v][2:v][3:v]concat=n=4:v=1:a=0,format=yuv420p", "-threads", "4", "-c:v", "libx264", "-preset", "veryfast", "-g", "12", "-movflags", "faststart"])
            .arg(&tmp)
            .status()
            .is_ok_and(|s| s.success());
        if !ok {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        std::fs::rename(&tmp, &p).unwrap();
    }
    Some(p)
}
fn call(app: &App, tool: &str, a: Value) -> Value {
    app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
#[test]
fn clips_are_divided_where_their_scenes_change() {
    let Some(file) = movie() else { return };
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [file]}));
    call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = app.project().media.values().next().unwrap().clone();
    assert_eq!(m.info.video[0].frames, 4 * SCENE);
    let r = call(&app, "media_analyze", json!({"op": "scene_cuts", "ids": [format!("media:{}", m.id)]}));
    assert_eq!(r["results"][0]["cuts"].as_array().unwrap().iter().map(|c| c["frame"].as_i64().unwrap()).collect::<Vec<_>>(), [20, 40, 60], "{r}");
    let rate = FrameRate::new(25, 1);
    type Make = fn(&App, &str);
    let mut seen = vec![];
    for (name, part, make) in [
        ("whole", ("0f", "80f"), (|_, _| ()) as Make),
        ("a part", ("27f", "71f"), |_, _| ()),
        ("between two cuts", ("22f", "38f"), |_, _| ()),
        ("twice as fast", ("0f", "80f"), |a, c| drop(call(a, "speed", json!({"op": "set", "clips": [c], "speed": 2})))),
        ("slower", ("13f", "61f"), |a, c| drop(call(a, "speed", json!({"op": "set", "clips": [c], "speed": 0.4})))),
        ("backwards", ("0f", "80f"), |a, c| drop(call(a, "speed", json!({"op": "set", "clips": [c], "speed": 1, "reverse": true})))),
        ("a part backwards, faster", ("15f", "65f"), |a, c| drop(call(a, "speed", json!({"op": "set", "clips": [c], "speed": 1.6, "reverse": true})))),
        ("a ramp", ("0f", "80f"), |a, c| drop(call(a, "speed", json!({"op": "ramp", "clip": c, "preset": "hero"})))),
        ("a ramp there and back", ("0f", "80f"), |a, c| drop(call(a, "speed", json!({"op": "points", "clip": c, "points": [{"t": 0, "src": 0.2}, {"t": 1.2, "src": 3.0}, {"t": 2.0, "src": 1.0}, {"t": 2.8, "src": 3.1}]})))),
        ("frozen", ("30f", "60f"), |a, c| drop(call(a, "param_set", json!({"target": c, "values": {"freeze": true}})))),
    ] {
        let held = app.project();
        let o = call(&app, "place", json!({"source": {"media": format!("media:{}", m.id), "in": part.0, "out": part.1}, "mode": "overwrite", "at": "50f"}));
        let c = o["video"][0].as_str().unwrap().to_string();
        make(&app, &c);
        let q = app.project().active().unwrap().clone();
        let clip = q.clip(c[5..].parse().unwrap()).unwrap().clone();
        // of every frame the scene that is shown; a cut is where it is another
        let scene = |n: i64| rate.to_frame(clip.source_time(rate.from_frame(n))).clamp(0, 79) / SCENE;
        let (a, b) = (rate.to_frame(clip.start), rate.to_frame_round(clip.end()));
        let want: Vec<i64> = (a + 1..b).filter(|n| scene(*n) != scene(*n - 1)).collect();
        let r = app.call(&Ctx::none(), "media_analyze", json!({"op": "split_at_cuts", "clips": [c]}));
        let q = app.project().active().unwrap().clone();
        let mut got: Vec<i64> = q.video[0].clips.iter().map(|c| rate.to_frame(c.start)).filter(|n| *n > a).collect();
        got.sort();
        assert_eq!(got, want, "{name}: {a}..{b} {:?}", r.map(|o| o.json));
        // every piece is of one scene
        for c in &q.video[0].clips {
            let s: std::collections::BTreeSet<i64> = (rate.to_frame(c.start)..rate.to_frame_round(c.end())).map(|n| rate.to_frame(c.source_time(rate.from_frame(n))).clamp(0, 79) / SCENE).collect();
            assert_eq!(s.len(), 1, "{name}: {s:?}");
        }
        seen.push((name, want.len()));
        app.engine.doc.reset((*held).clone());
    }
    println!("{seen:?}");
    for (name, n) in [("whole", 3), ("between two cuts", 0), ("backwards", 3), ("frozen", 0)] {
        assert_eq!(seen.iter().find(|s| s.0 == name).unwrap().1, n, "{name}");
    }
    assert!(seen.iter().find(|s| s.0 == "a ramp there and back").unwrap().1 >= 6, "{seen:?}");
}
/// Pieces whose handles stand still: each of them is a subclip of its scene, so that a dissolve over a cut, and a trim, show nothing of the next one.
#[test]
fn pieces_keep_to_their_scenes() {
    let Some(file) = movie() else { return };
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [file]}));
    call(&app, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    let m = app.project().media.values().next().unwrap().clone();
    let rate = FrameRate::new(25, 1);
    for (name, speed, reverse) in [("as it is", 1.0, false), ("backwards", 1.0, true), ("slower", 0.5, false)] {
        // (with sound, so that there are linked clips)
        app.engine.doc.edit("sound", "", |p| {
            let i = &mut p.media_mut(m.id)?.info;
            if i.audio.is_empty() {
                i.audio.push(AudioStream { sample_rate: 48000, channels: 2, duration: rate.from_frame(80), ..Default::default() })
            }
            Ok(())
        }).unwrap();
        let held = app.project();
        let o = call(&app, "place", json!({"source": {"media": format!("media:{}", m.id), "in": "5f", "out": "75f"}, "mode": "overwrite", "at": "50f"}));
        let c = o["video"][0].as_str().unwrap().to_string();
        call(&app, "speed", json!({"op": "set", "clips": [c], "speed": speed, "reverse": reverse}));
        let n = app.engine.doc.position().0;
        let o = call(&app, "media_analyze", json!({"op": "split_at_cuts", "clips": [c], "handles": "freeze"}));
        assert_eq!((o["cuts"].as_i64(), app.engine.doc.position().0), (Some(3), n + 1), "{name}: {o}");
        let p = app.project();
        let q = p.active().unwrap().clone();
        assert_eq!(q.video[0].clips.len(), 4);
        // every piece is of an item that ends where its scene does
        for c in &q.video[0].clips {
            let item = &p.media[&c.media];
            let mid = rate.to_frame(c.source_time(rate.snap_down(c.start + c.dur / 2))) / SCENE;
            assert_eq!(item.limit, Some([rate.from_frame(mid * SCENE), rate.from_frame((mid + 1) * SCENE)]), "{name}");
            assert!(item.path == m.path && item.name != m.name, "{name}: {}", item.name);
            let sound: Vec<_> = q.audio[0].clips.iter().filter(|x| x.link == c.link).collect();
            assert!(c.link != 0 && sound.len() == 1 && sound[0].media == c.media && sound[0].start == c.start, "{name}: its sound goes with it");
        }
        // a trim stops there
        let first = q.video[0].clips[0].clone();
        let e = call(&app, "trim", json!({"op": "ripple", "clip": format!("clip:{}", first.id), "edge": "tail", "delta": "10f"}));
        assert_eq!((e["applied_f"].as_i64(), e["clamped"].as_bool()), (Some(0), Some(true)), "{name}: {e}");
        // dissolves show the frames beside the cut, standing still
        for c in &q.video[0].clips[1..] {
            call(&app, "transition", json!({"op": "set", "edits": [format!("clip:{}.head", c.id)], "type": "cross_dissolve", "dur": "8f"}));
        }
        let p = app.project();
        let q = p.active().unwrap().clone();
        for w in q.video[0].clips.windows(2) {
            let cut = rate.to_frame(w[1].start);
            for n in cut - 4..cut + 4 {
                for c in w {
                    let x = p.shown(c, TrackKind::Video, rate.from_frame(n));
                    let of = rate.to_frame(c.source_time(rate.snap_down(c.start + c.dur / 2))) / SCENE;
                    assert_eq!(rate.to_frame(x.t) / SCENE, of, "{name}: frame {n} shows another scene of clip {}", c.id);
                }
            }
        }
        // another clip of the same recording: the same items, none twice
        let items = p.media.len();
        let o = call(&app, "place", json!({"source": {"media": format!("media:{}", m.id), "in": "10f", "out": "70f"}, "mode": "append"}));
        let c = o["video"][0].as_str().unwrap().to_string();
        let o = call(&app, "media_analyze", json!({"op": "split_at_cuts", "clips": [c], "handles": "freeze"}));
        assert_eq!((o["cuts"].as_i64(), app.project().media.len()), (Some(3), items), "{name}: {o}");
        // again: nothing more
        let items = p.media.len();
        call(&app, "media_analyze", json!({"op": "split_at_cuts", "clips": ["all"], "handles": "freeze"}));
        assert_eq!(app.project().media.len(), items, "{name}");
        app.engine.doc.reset((*held).clone());
    }
}
