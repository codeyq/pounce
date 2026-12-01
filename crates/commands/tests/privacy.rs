//! Faces are found, followed, covered, and what a detector still finds is measured: on rendered people whose places are known.
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use people::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use serde_json::{Value, json};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;

const N: usize = 60;
fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap()
}
/// Two people: one walks to the right, one stands on the right and leaves the picture after two thirds.
fn places(i: usize) -> Vec<Place> {
    let t = i as f32 / N as f32;
    let mut v = vec![Place { who: Person { yaw: 0.25 * (t * 6.0).sin(), ..Person::cast(0) }, head: [0.15 + 0.35 * t, 0.42 + 0.03 * (t * 9.0).sin()], size: 0.17 }];
    if i < N * 2 / 3 {
        v.push(Place { who: Person { yaw: -0.2, ..Person::cast(1) }, head: [0.78, 0.45], size: 0.15 });
    }
    v
}
fn footage() -> Option<PathBuf> {
    let dir = root().join("target/scratch/privacy");
    let out = dir.join("people-2.mp4");
    if out.is_file() {
        return Some(out);
    }
    std::fs::create_dir_all(&dir).ok()?;
    let tmp = dir.join(format!("people-{}.mp4", std::process::id()));
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "bgra", "-s", "960x540", "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-crf", "14", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    for i in 0..N {
        pipe.write_all(&portrait(960, 540, &places(i), 1.0).bgra).ok()?;
    }
    drop(pipe);
    if !c.wait().ok()?.success() {
        return None;
    }
    std::fs::rename(&tmp, &out).ok()?;
    Some(out)
}
fn call(app: &Arc<App>, tool: &str, a: Value) -> Value {
    pn_gpu::autorelease(|| app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json
}
#[test]
fn faces_are_covered_for_every_frame_they_are_seen() {
    let Some(file) = footage() else {
        skips::missing("ffmpeg");
        return;
    };
    set_cache_dir(Some(root().join("target/scratch/privacy/cache")));
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [file]}));
    let m = *app.project().media.keys().next().unwrap();
    call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
    let before = app.engine.doc.revision();
    let seq = app.project().active().unwrap().clone();
    let clip = format!("clip:{}", seq.video[0].clips[0].id);
    // how many are there for a detector to find
    let all = call(&app, "privacy", json!({"op": "check", "clips": [clip], "step": 1}));
    let there = all["faces_found"].as_u64().unwrap();
    assert!(there as usize >= N * 3 / 2, "{all}");
    let r = pn_gpu::autorelease(|| app.call(&Ctx::none(), "privacy", json!({"op": "find", "clips": [clip]}))).unwrap();
    let entries = r.json["entries"].as_array().unwrap().clone();
    assert!(entries.len() == 2 && r.images.len() == 1, "{}", r.json);
    assert_eq!(app.engine.doc.revision(), before, "a review changes nothing");
    let o = call(&app, "privacy", json!({"op": "apply", "review": r.json["review"]}));
    assert!(o["nodes"].as_u64().unwrap() >= 2, "{o}");
    let left = call(&app, "privacy", json!({"op": "check", "clips": [clip], "step": 1}));
    let missed = left["faces_found"].as_u64().unwrap();
    println!("{there} faces in {N} frames, {missed} still recognised after covering ({:.2} %)", missed as f64 * 100.0 / there as f64);
    assert!(missed as f64 <= 0.01 * there as f64, "{left}");
    // where it is not seen nothing is covered: the second person's place, after they left
    let px = |t: &str| {
        let f = std::env::temp_dir().join(format!("pn-privacy-{}.png", std::process::id()));
        call(&app, "frame_save", json!({"op": "frame", "at": t, "path": f, "overwrite": true}));
        let i = pn_media::load_image(&f).unwrap();
        let _ = std::fs::remove_file(&f);
        i
    };
    let covered = px("2.2");
    call(&app, "history", json!({"op": "undo"}));
    let plain = px("2.2");
    let d = |x0: f32, x1: f32| {
        let (w, h) = (plain.w as usize, plain.h as usize);
        let mut s = 0.0f32;
        for y in (h / 4)..(h * 2 / 3) {
            for x in (x0 * w as f32) as usize..(x1 * w as f32) as usize {
                s += (covered.px[y * w + x][1] - plain.px[y * w + x][1]).abs();
            }
        }
        s
    };
    assert!(d(0.68, 0.9) < 0.02 * d(0.2, 0.6).max(1.0), "{} {}", d(0.68, 0.9), d(0.2, 0.6));
    // one of them stays visible
    let keep = entries[1]["entry"].as_str().unwrap();
    call(&app, "privacy", json!({"op": "apply", "review": r.json["review"], "exclude": [keep], "style": "blur"}));
    let one = call(&app, "privacy", json!({"op": "check", "clips": [clip], "step": 1}))["faces_found"].as_u64().unwrap();
    assert!(one > 0 && one < there, "{one} of {there}");
    assert_eq!(call(&app, "privacy", json!({"op": "list"}))["clips"][0]["covered"].as_array().unwrap().iter().filter(|e| e.as_str() == Some(keep)).count(), 0);
    call(&app, "privacy", json!({"op": "remove", "clips": [clip]}));
    assert!(call(&app, "privacy", json!({"op": "list"}))["clips"].as_array().unwrap().is_empty());
    let e = format!("{:#}", app.call(&Ctx::none(), "privacy", json!({"op": "apply", "review": "review:99"})).err().unwrap());
    assert!(e.contains("op=find"), "{e}");
    app.engine.shutdown(false);
}
/// What was found is of the recording that was looked at.
#[test]
fn a_review_is_of_what_was_looked_at() {
    let Some(file) = footage() else { return skips::missing("ffmpeg") };
    let dir = root().join(format!("target/scratch/privacy/replaced-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let take = dir.join("take.mp4");
    std::fs::copy(&file, &take).unwrap();
    set_cache_dir(Some(root().join("target/scratch/privacy/cache")));
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [take]}));
    let m = *app.project().media.keys().next().unwrap();
    call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
    let clip = format!("clip:{}", app.project().active().unwrap().video[0].clips[0].id);
    let r = call(&app, "privacy", json!({"op": "find", "clips": [clip]}));
    // the same pictures with something behind them are another file
    let mut b = std::fs::read(&take).unwrap();
    b.extend(16u32.to_be_bytes());
    b.extend(b"freexxxxxxxx");
    std::fs::write(&take, b).unwrap();
    let e = app.call(&Ctx { actor: "agent:t", ..Ctx::none() }, "privacy", json!({"op": "apply", "review": r["review"]}));
    let said = e.map(|o| o.json.to_string()).map_err(|e| format!("{e:#}"));
    assert!(said.as_ref().is_err_and(|e| e.contains("find again")), "{said:?}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Frames of a timeline, as a movie of recorded pictures.
fn filmed(app: &Arc<App>, name: &str) -> Option<PathBuf> {
    let dir = root().join("target/scratch/privacy");
    std::fs::create_dir_all(&dir).ok()?;
    let (out, tmp) = (dir.join(format!("{name}-{}.mp4", std::process::id())), dir.join(format!("{name}-tmp-{}.mp4", std::process::id())));
    let s = app.project().active().unwrap().clone();
    let mut c = std::process::Command::new("ffmpeg")
        .args(["-y", "-v", "error", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", &format!("{}x{}", s.width, s.height), "-r", "25", "-i", "-", "-c:v", "libx264", "-threads", "4", "-preset", "fast", "-crf", "16", "-g", "25", "-pix_fmt", "yuv420p"])
        .arg(&tmp)
        .stdin(std::process::Stdio::piped())
        .spawn()
        .ok()?;
    let mut pipe = c.stdin.take()?;
    for f in 0..s.frame_count() {
        let i = pn_gpu::autorelease(|| app.engine.render_frame(&s, s.rate.from_frame(f), &pn_render::RenderOpts::new(s.width, s.height))).ok()?;
        let px: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        pipe.write_all(&px).ok()?;
    }
    drop(pipe);
    c.wait().ok()?.success().then_some(())?;
    std::fs::rename(&tmp, &out).ok()?;
    Some(out)
}
/// (ai-privacy) Number plates whose places are known, one that goes through the picture and one that stands, beside text that is none: each plate is an entry
/// with what it says, what is covered is not read any more in at most one picture of a hundred, and the other text stays readable.
#[test]
fn plates_are_covered_for_every_frame_they_are_seen() {
    let made = App::new(Engine::new());
    call(&made, "timeline", json!({"op": "create", "name": "Street", "rate": "25", "size": [960, 540]}));
    let ground = call(&made, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}))["video"][0].as_str().unwrap().replace("clip:", "generator:");
    call(&made, "param_set", json!({"target": ground, "values": {"color": "#56606A"}}));
    let mut title = |text: &str, x: f64, y: f64, size: i64| -> String {
        let o = call(&made, "title", json!({"op": "add", "text": text, "at": 0, "dur": "1", "values": {"font": "Helvetica Bold", "size": size, "color": "#101010", "box": true, "box_color": "#F4F4F0", "position": [x, y]}}));
        o["clip"].as_str().map(String::from).unwrap_or_else(|| format!("clip:{}", made.project().active().unwrap().video.last().unwrap().clips[0].id))
    };
    title("GARAGE", 0.8, 0.12, 44);
    title("KX 4521", 0.75, 0.8, 52);
    let moving = title("B 7390 TZ", 0.2, 0.4, 56);
    for (at, x) in [(0.0, 0.18), (0.96, 0.5)] {
        call(&made, "keyframe", json!({"op": "add", "target": moving.replace("clip:", "title:"), "param": "position", "at": at, "vec": [x, 0.4], "interp": "linear"}));
    }
    let Some(file) = filmed(&made, "plates") else { return skips::missing("ffmpeg") };
    set_cache_dir(Some(root().join("target/scratch/privacy/cache")));
    let app = App::new(Engine::new());
    call(&app, "media_import", json!({"paths": [file]}));
    let m = *app.project().media.keys().next().unwrap();
    call(&app, "timeline", json!({"op": "from_media", "name": "T", "media": [format!("media:{m}")]}));
    let clip = format!("clip:{}", app.project().active().unwrap().video[0].clips[0].id);
    let check = |step: i64| call(&app, "privacy", json!({"op": "check", "clips": [clip], "kinds": ["plates"], "step": step}));
    let all = check(1);
    let there = all["plates_found"].as_u64().unwrap();
    assert!(there >= 2 * 25 * 9 / 10 && all["faces_found"] == 0 && all["pass"] == false, "{all}");
    let r = call(&app, "privacy", json!({"op": "find", "clips": [clip], "kinds": ["plates"]}));
    let entries = r["entries"].as_array().unwrap().clone();
    let says: Vec<String> = entries.iter().map(|e| e["seen"][0]["text"].as_str().unwrap_or("").chars().filter(|c| c.is_alphanumeric()).collect()).collect();
    assert!(entries.len() == 2 && says.iter().any(|s| s == "KX4521") && says.iter().any(|s| s == "B7390TZ"), "{r}");
    call(&app, "privacy", json!({"op": "apply", "review": r["review"]}));
    let left = check(1);
    let missed = left["plates_found"].as_u64().unwrap();
    println!("{there} plates in 25 frames, {missed} still read after covering");
    assert!(missed as f64 <= 0.01 * there as f64, "{left}");
    // a check that is not told what to look for looks for what was covered; one that leaves pictures out finds nothing, and is no pass
    let o = call(&app, "privacy", json!({"op": "check", "clips": [clip]}));
    assert!(o["plates_found"] == 0 && o["pass"] == true, "{o}");
    let o = call(&app, "privacy", json!({"op": "check", "clips": [clip], "step": 5}));
    assert!(o["plates_found"] == 0 && o["pass"] == false && o["frames_not_judged"] == 20, "{o}");
    // what is no plate is read as before
    let at = |t: &str| {
        let f = std::env::temp_dir().join(format!("pn-plates-{}.png", std::process::id()));
        call(&app, "frame_save", json!({"op": "frame", "at": t, "path": f, "overwrite": true}));
        let i = pn_media::load_image(&f).unwrap();
        let _ = std::fs::remove_file(&f);
        let rgb: Vec<u8> = i.px.iter().flat_map(|p| [0, 1, 2].map(|k| (p[k].clamp(0.0, 1.0) * 255.0).round() as u8)).collect();
        pn_vision::apple::text(&pn_vision::frames::Picture::from_rgb(i.w, i.h, &rgb), &["en-US"], true, None).unwrap().into_iter().map(|l| l.text).collect::<Vec<_>>()
    };
    let read = at("0.48");
    assert!(read.iter().any(|t| t.contains("GARAGE")) && !read.iter().any(|t| t.contains("4521") || t.contains("7390")), "{read:?}");
    // one of them stays
    call(&app, "history", json!({"op": "undo"}));
    call(&app, "privacy", json!({"op": "apply", "review": r["review"], "exclude": [entries[0]["entry"]]}));
    let one = check(5)["plates_found"].as_u64().unwrap();
    assert!(one >= 4 && one <= 5, "{one}");
    let _ = std::fs::remove_file(file_of(&app));
}
fn file_of(app: &Arc<App>) -> PathBuf {
    PathBuf::from(&app.project().media.values().next().unwrap().path)
}
