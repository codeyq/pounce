//! out-smart-copy and out-patch by command. What nothing has changed is in the movie byte for byte as it was recorded; what was changed is not taken over, and
//! it is said why. The tests that are not ignored use no encoder: a movie of which everything is taken over needs none. The others are of the encoder class.
mod common;
use common::*;
use pn_demux::Kind;
use pn_media::AudioCodec;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const PR: &[&str] = &["-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
const AVC: &[&str] = &["-c:v", "libx264", "-g", "10", "-keyint_min", "10", "-sc_threshold", "0", "-bf", "2", "-x264-params", "open-gop=0", "-qp", "14", "-pix_fmt", "yuv420p", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
const HEVC: &[&str] = &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "keyint=10:min-keyint=10:scenecut=0:open-gop=0:bframes=2:log-level=error", "-tag:v", "hvc1", "-pix_fmt", "yuv420p10le", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
fn make(f: &Path, src: &str, coding: &[&str]) -> bool {
    let src = format!("{src}=size=320x180:rate=25,trim=end_frame=100,format=yuv422p10le,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709");
    Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", &src, "-f", "lavfi", "-i", "sine=440:r=48000:d=4", "-c:a", "pcm_s16le", "-shortest"]).args(coding).args(["-threads", "4"]).arg(f).status().is_ok_and(|s| s.success())
}
/// Pictures of a movie as they are coded, in the order in which they are seen.
fn coded(f: &Path) -> Vec<Vec<u8>> {
    let c = pn_demux::open(f).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == Kind::Video).unwrap();
    let i = pn_demux::frame_index(t);
    i.frames.iter().map(|x| c.read_sample(t, &t.samples[x.0 as usize]).unwrap()).collect()
}
/// What another program sees: a hash of every picture, decoded strictly, without a word of complaint. (What ffmpeg says of a movie that it only copies is said
/// by its reader of headers, which knows no second sample entry of H.264; its decoder takes every one.)
fn seen(f: &Path) -> Vec<String> {
    let run = |how: &[&str]| {
        let o = Command::new("ffmpeg").args(["-v", "warning", "-threads", "1", "-xerror", "-err_detect", "explode", "-i"]).arg(f).args(["-map", "0:v:0"]).args(how).args(["-f", "framemd5", "-"]).output().unwrap();
        let said: Vec<String> = String::from_utf8_lossy(&o.stderr).lines().filter(|l| !l.contains("Guessed Channel Layout") && !l.contains("Last message repeated")).map(|l| l.split("] ").last().unwrap().to_string()).collect();
        (o.status.success(), said, o.stdout)
    };
    let (ok, said, out) = run(&[]);
    let of_headers = run(&["-c", "copy"]).1;
    let said: Vec<String> = said.into_iter().filter(|l| !of_headers.contains(l)).collect();
    assert!(ok && said.is_empty(), "{}: {said:?}", f.display());
    String::from_utf8_lossy(&out).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect()
}
fn film(name: &str, coding: &[&str], ext: &str, more: &[(&str, &[&str])]) -> Option<(Kit, Vec<(PathBuf, String)>)> {
    let k = empty(name);
    let mut out = vec![];
    for (i, (src, c)) in [("testsrc2", coding), ("mandelbrot", coding)].into_iter().chain(more.iter().copied()).enumerate() {
        let f = k.dir.join(format!("{i}.{ext}"));
        if !make(&f, src, c) {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        let id = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        out.push((f, id));
    }
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    Some((k, out))
}
fn place(k: &Kit, m: &str, a: usize, b: usize) -> String {
    k.ok("place", json!({"source": {"media": m, "in": a as f64 / 25.0, "out": b as f64 / 25.0}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
}
fn render(k: &Kit, f: &Path, set: Value) -> Value {
    let o = k.ok("render", json!({"op": "add", "path": f, "settings": set}));
    k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}))
}
#[test]
fn everything_untouched_is_taken_over() {
    for (name, coding, codec, ext, cut, gop) in [("pr", PR, "prores422_hq", "mov", [(7usize, 33usize), (41, 60), (12, 13)], 1usize), ("avc", AVC, "h264", "mp4", [(10, 40), (50, 70), (0, 10)], 10), ("hevc", HEVC, "hevc10", "mov", [(20, 50), (0, 30), (90, 100)], 10)] {
        let Some((k, m)) = film(&format!("b-through-{name}"), coding, ext, &[]) else { return };
        let mut want = vec![];
        let was: Vec<Vec<Vec<u8>>> = m.iter().map(|x| coded(&x.0)).collect();
        let hashes: Vec<Vec<String>> = m.iter().map(|x| seen(&x.0)).collect();
        let mut pictures = vec![];
        for (i, (a, b)) in cut.into_iter().enumerate() {
            place(&k, &m[i % 2].1, a, b);
            want.extend(was[i % 2][a..b].iter().cloned());
            pictures.extend(hashes[i % 2][a..b].iter().cloned());
        }
        let out = k.dir.join(format!("out.{ext}"));
        let r = render(&k, &out, json!({"codec": codec, "passthrough": true, "audio": if ext == "mov" { "pcm16" } else { "aac" }}));
        assert_eq!(r["state"], "done", "{name}: {r}");
        assert_eq!(r["copied_frames"].as_u64(), Some(want.len() as u64), "{name}: {r}");
        assert!(r["warnings"].as_array().is_none_or(|w| w.is_empty()), "{name}: {r}");
        let now = coded(&out);
        assert_eq!(now.len(), want.len(), "{name}");
        for (i, (a, b)) in now.iter().zip(&want).enumerate() {
            assert!(a == b, "{name}: picture {i} (groups of {gop})");
        }
        // another program sees the pictures of the recordings, and Pounce counts them
        assert_eq!(seen(&out), pictures, "{name}");
        let i = pn_media::probe(&out).unwrap();
        assert!(i.video[0].frames == want.len() as i64 && i.video[0].rate == pn_base::FrameRate::new(25, 1) && i.has_audio(), "{name}");
        let x = pn_media::open_video(&out, 0, Default::default()).unwrap();
        for n in [0, want.len() as i64 / 2, want.len() as i64 - 1] {
            assert!(!x.get(n).unwrap().concealed, "{name}: {n}");
        }
        // no part of it is left beside the file
        assert!(std::fs::read_dir(&k.dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with('.')), "{name}");
        let _ = AudioCodec::None;
    }
}
/// Recordings whose coding is set up in different ways stand in one movie.
#[test]
fn two_ways_of_coding_in_one_movie() {
    let other: Vec<&str> = AVC.iter().map(|x| if *x == "open-gop=0" { "open-gop=0:cabac=0:ref=1" } else { x }).collect();
    let Some((k, m)) = film("b-through-two", AVC, "mov", &[("mandelbrot", &other)]) else { return };
    let was: Vec<Vec<Vec<u8>>> = m.iter().map(|x| coded(&x.0)).collect();
    let hashes: Vec<Vec<String>> = m.iter().map(|x| seen(&x.0)).collect();
    let (mut want, mut pictures) = (vec![], vec![]);
    for (i, a, b) in [(0, 0, 20), (2, 30, 50), (0, 20, 40), (2, 0, 10)] {
        place(&k, &m[i].1, a, b);
        want.extend(was[i][a..b].iter().cloned());
        pictures.extend(hashes[i][a..b].iter().cloned());
    }
    let out = k.dir.join("out.mov");
    let r = render(&k, &out, json!({"codec": "h264", "passthrough": true, "audio": "none"}));
    assert!(r["state"] == "done" && r["copied_frames"] == 70, "{r}");
    assert!(coded(&out) == want);
    assert_eq!(seen(&out), pictures);
}
/// What was changed is not taken over, and it is said why. (It would be encoded: here is no encoder, the job ends with that.)
#[test]
fn what_was_changed_is_not_taken_over() {
    let Some((k, m)) = film("b-through-no", PR, "mov", &[("testsrc2", AVC)]) else { return };
    let why = |k: &Kit, set: Value| -> String {
        let out = k.dir.join("no.mov");
        let mut s = json!({"codec": "prores422_hq", "passthrough": true, "audio": "none"});
        set.as_object().unwrap().iter().for_each(|(a, b)| s[a] = b.clone());
        let r = render(k, &out, s);
        assert!(r["state"] == "failed" && r["copied_frames"].is_null() && !out.exists(), "{r}");
        // (then it is a movie like any other: nothing is made beside it)
        assert!(!r["error"].as_str().unwrap_or("").contains(".parts-"), "{r}");
        r["warnings"].to_string()
    };
    let c = place(&k, &m[0].1, 0, 30);
    let target = |v: Value| k.ok("param_set", json!({"target": c, "values": v}));
    // a movie of another codec, size, with words over it
    assert!(why(&k, json!({"codec": "prores422"})).contains("codec"));
    assert!(why(&k, json!({"width": 160, "height": 90})).contains("size"));
    assert!(why(&k, json!({"burn_timecode": true})).contains("written over"));
    // the clip itself
    for (v, back) in [(json!({"opacity": 90}), json!({"opacity": 100})), (json!({"zoom": [1.02, 1.02]}), json!({"zoom": [1, 1]}))] {
        target(v);
        why(&k, json!({}));
        target(back);
    }
    let n = k.ok("grade_node", json!({"op": "add", "clip": c}))["node"].as_u64().unwrap();
    k.ok("param_set", json!({"target": format!("node:{}/{n}", &c[5..]), "values": {"exposure": 0.5}}));
    why(&k, json!({}));
    // (without grades it is what it was)
    let r = render(&k, &k.dir.join("flat.mov"), json!({"codec": "prores422_hq", "passthrough": true, "audio": "none", "bypass_grades": true}));
    assert!(r["state"] == "done" && r["copied_frames"] == 30, "{r}");
    k.ok("grade", json!({"op": "reset", "clip": c}));
    // a grade that is nothing where three pictures are looked at
    let n = k.ok("grade_node", json!({"op": "add", "clip": c}))["node"].as_u64().unwrap();
    let node = format!("node:{}/{n}", &c[5..]);
    for (at, v) in [(0, 0.0), (6, 0.5), (12, 0.0), (18, 0.0), (22, 0.5), (26, 0.0)] {
        k.ok("keyframe", json!({"op": "add", "target": node, "param": "exposure", "at": at as f64 / 25.0, "value": v}));
    }
    why(&k, json!({}));
    k.ok("grade", json!({"op": "reset", "clip": c}));
    // words that are burnt in between them
    k.ok("subtitle", json!({"op": "add", "at": 0.16, "dur": 0.2, "text": "Words"}));
    let r = render(&k, &k.dir.join("words.mov"), json!({"codec": "prores422_hq", "passthrough": true, "audio": "none", "burn_subtitles": true}));
    assert!(r["state"] == "failed" && r["error"].as_str().unwrap().contains(".parts-"), "{r}");
    let r = render(&k, &k.dir.join("wordless.mov"), json!({"codec": "prores422_hq", "passthrough": true, "audio": "none", "burn_subtitles": false}));
    assert!(r["state"] == "done" && r["copied_frames"] == 30, "{r}");
    k.ok("track", json!({"op": "remove", "track": "S1"}));
    // a recording that is read as something else than it says
    k.ok("media_set", json!({"op": "set", "ids": [m[0].1], "values": {"color_space": "slog3-sgamut3cine"}}));
    assert!(why(&k, json!({})).contains("nothing done to it"));
    k.ok("media_set", json!({"op": "set", "ids": [m[0].1], "values": {"color_space": "auto"}}));
    // a title above, a transition, another recording's codec
    k.ok("title", json!({"op": "add", "text": "x", "at": 0.0, "duration": 0.4}));
    let r = render(&k, &k.dir.join("title.mov"), json!({"codec": "prores422_hq", "passthrough": true, "audio": "none"}));
    // (the twenty frames beside it are taken over, the ten of it would be encoded)
    assert!(r["state"] == "failed" && r["error"].as_str().unwrap().contains(".parts-"), "{r}");
    k.app.engine.doc.undo();
    k.ok("edit", json!({"op": "delete", "clips": [c]}));
    place(&k, &m[2].1, 0, 20);
    assert!(why(&k, json!({})).contains("codec"));
    // an output whose colours are others
    k.ok("edit", json!({"op": "delete", "clips": [k.p().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).next().unwrap()]}));
    place(&k, &m[0].1, 0, 20);
    assert!(why(&k, json!({"color_space": "pq"})).contains("nothing done to it"));
    // and what cannot be asked for
    for set in [json!({"kind": "image_sequence"}), json!({"codec": "prores4444", "alpha": "straight"})] {
        let mut s = json!({"passthrough": true});
        set.as_object().unwrap().iter().for_each(|(a, b)| s[a] = b.clone());
        let e = k.no("render", json!({"op": "validate", "path": k.dir.join("x.mov"), "settings": s}));
        assert!(e.contains("passthrough"), "{e}");
    }
}
#[test]
fn what_cannot_be_patched_is_refused() {
    let Some((k, m)) = film("b-patch-no", PR, "mov", &[("testsrc2", AVC)]) else { return };
    place(&k, &m[0].1, 0, 30);
    let patch = |v: Value| {
        let mut a = json!({"op": "patch", "path": m[1].0, "from": "5f", "to": "10f", "picture": 20, "overwrite": true, "start": false});
        v.as_object().unwrap().iter().for_each(|(x, y)| if y.is_null() { a.as_object_mut().unwrap().remove(x); } else { a[x] = y.clone() });
        // (as a person: an agent that has not the right is refused before all this)
        format!("{:#}", k.run_as(&pn_commands::Ctx { actor: "cli", ..pn_commands::Ctx::none() }, "render", a).unwrap_err())
    };
    assert!(patch(json!({"path": k.dir.join("nothing.mov")})).contains("not there"));
    assert!(patch(json!({"path": m[2].0})).contains("stand alone"));
    assert!(patch(json!({"picture": 97})).contains("which has 100"));
    assert!(patch(json!({"picture": null})).contains("no timecode"));
    assert!(patch(json!({"overwrite": false})).contains("changes"));
    assert!(patch(json!({"from": null, "to": null})).contains("from and to"));
    // its timecode says which picture the range begins with
    std::fs::create_dir(k.dir.join("masters")).unwrap();
    let f = k.dir.join("masters/clock.mov");
    let made = Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&m[1].0).args(["-map", "0:v", "-c", "copy", "-timecode", "00:00:00:03"]).arg(&f).status();
    assert!(made.is_ok_and(|s| s.success()));
    let o = k.ok("render", json!({"op": "patch", "path": f, "from": "5f", "to": "10f", "dry_run": true}));
    assert_eq!(o["patch"], json!({"first_picture": 2, "pictures": 5, "of": 100}), "{o}");
    // recordings of the project are never patched
    let e = patch(json!({}));
    assert!(e.contains("media of this project") || e.contains("cannot write"), "{e}");
}
// ---------------------------------------------------------------- with the encoder
/// Outside of what was changed the movie is the recordings byte for byte; what was changed is made, and all of it is seen in its place.
#[test]
#[ignore = "uses the hardware encoder"]
fn only_what_was_changed_is_encoded() {
    for (name, coding, codec, ext, gop) in [("pr", PR, "prores422_hq", "mov", 1usize), ("avc", AVC, "h264", "mp4", 10), ("hevc", HEVC, "hevc10", "mov", 10)] {
        let Some((k, m)) = film(&format!("b-through-mixed-{name}"), coding, ext, &[]) else { return };
        let was: Vec<Vec<Vec<u8>>> = m.iter().map(|x| coded(&x.0)).collect();
        // 13..77 of the first one; ten frames of the second one, brighter; 40..70 of the second one
        place(&k, &m[0].1, 13, 77);
        let c = place(&k, &m[1].1, 0, 10);
        place(&k, &m[1].1, 40, 70);
        let n = k.ok("grade_node", json!({"op": "add", "clip": c}))["node"].as_u64().unwrap();
        k.ok("param_set", json!({"target": format!("node:{}/{n}", &c[5..]), "values": {"exposure": 0.5}}));
        let out = k.dir.join(format!("out.{ext}"));
        let r = render(&k, &out, json!({"codec": codec, "passthrough": true, "audio": "aac", "quality": 0.9}));
        assert_eq!(r["state"], "done", "{name}: {r}");
        // whole groups of the first one from 20 to 70, or all of it
        let (a, b) = if gop == 1 { (13, 77) } else { (20, 70) };
        assert_eq!(r["copied_frames"].as_u64(), Some((b - a + 30) as u64), "{name}: {r}");
        let now = coded(&out);
        assert_eq!(now.len(), 104, "{name}");
        for i in 0..104usize {
            let same = match i {
                i if (a - 13..b - 13).contains(&i) => now[i] == was[0][i + 13],
                i if i >= 74 => now[i] == was[1][i - 74 + 40],
                _ => continue,
            };
            assert!(same, "{name}: picture {i} is not as it was recorded");
        }
        let (there, whole) = (seen(&out), m.iter().map(|x| seen(&x.0)).collect::<Vec<_>>());
        assert_eq!(there.len(), 104, "{name}");
        assert!(there[a - 13..b - 13] == whole[0][a..b] && there[74..] == whole[1][40..70], "{name}: another program sees other pictures");
        // every picture is what the timeline shows
        let q = k.p().active().unwrap().clone();
        let x = pn_media::open_video(&out, 0, Default::default()).unwrap();
        for n in [0i64, 3, 6, 7, 8, 30, 56, 57, 60, 63, 64, 66, 73, 74, 75, 103] {
            let f = x.get(n).unwrap();
            let wide = matches!(f.layout, pn_media::Layout::BiPlanar { bits, .. } if bits > 8);
            let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, q.rate.from_frame(n), &pn_render::RenderOpts::new(320, 180)).unwrap());
            let luma: Vec<f64> = f.pb.map_read(0, |b, row| (0..180usize).flat_map(|y| (0..320usize).map(move |x| (x, y))).map(|(x, y)| if wide { u16::from_le_bytes([b[y * row + x * 2], b[y * row + x * 2 + 1]]) as f64 / 256.0 } else { b[y * row + x] as f64 }).collect()).unwrap();
            let off = luma.iter().zip(&i.px).map(|(a, p)| (a - (16.0 + 219.0 * (0.2126 * p[0].clamp(0.0, 1.0) + 0.7152 * p[1].clamp(0.0, 1.0) + 0.0722 * p[2].clamp(0.0, 1.0)) as f64)).abs()).sum::<f64>() / luma.len() as f64;
            assert!(off < 2.5, "{name}: picture {n} is {off:.2} off what is shown");
        }
        assert!(std::fs::read_dir(&k.dir).unwrap().flatten().all(|e| !e.file_name().to_string_lossy().starts_with('.')), "{name}");
    }
}
/// A master that Pounce wrote: twelve pictures of it are made again, every other one is what it was, byte for byte, and so is its sound.
#[test]
#[ignore = "uses the hardware encoder"]
fn a_range_of_a_master_is_made_again() {
    for (codec, ext, more) in [("prores422_hq", "mov", json!({})), ("prores4444", "mov", json!({})), ("hevc10", "mov", json!({"all_intra": true, "bitrate_mbps": 40})), ("h264", "mp4", json!({"all_intra": true, "quality": 0.8}))] {
        let Some((k, m)) = film(&format!("b-patch-{codec}"), PR, "mov", &[]) else { return };
        let c = place(&k, &m[0].1, 0, 100);
        let out = k.dir.join(format!("master.{ext}"));
        let mut s = json!({"codec": codec, "audio": if ext == "mov" { "pcm24" } else { "aac" }});
        more.as_object().unwrap().iter().for_each(|(a, b)| s[a] = b.clone());
        assert_eq!(render(&k, &out, s.clone())["state"], "done");
        let (was, before, heard) = (coded(&out), seen(&out), sound(&out));
        // the cut is mended: another picture from 40 to 52
        let n = k.ok("grade_node", json!({"op": "add", "clip": c}))["node"].as_u64().unwrap();
        k.ok("param_set", json!({"target": format!("node:{}/{n}", &c[5..]), "values": {"exposure": 1.0, "saturation": -80}}));
        // (agreed to by name; the place by the timecode of the master, or said)
        let mut a = json!({"op": "patch", "path": out, "from": "40f", "to": "52f", "overwrite": true});
        if !more.as_object().unwrap().is_empty() {
            a["settings"] = more.clone();
        }
        let o = k.ok("render", a);
        assert!(o["patch"]["first_picture"] == 40 && o["patch"]["pictures"] == 12, "{o}");
        let r = k.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
        assert_eq!(r["state"], "done", "{codec}: {r}");
        let (now, after) = (coded(&out), seen(&out));
        assert_eq!((now.len(), after.len()), (100, 100), "{codec}");
        for i in 0..100 {
            assert_eq!(now[i] == was[i], !(40..52).contains(&i), "{codec}: picture {i}");
            assert_eq!(after[i] == before[i], !(40..52).contains(&i), "{codec}: picture {i} as others see it");
        }
        assert!(sound(&out) == heard, "{codec}: the sound");
        // the new pictures are those of the timeline
        let q = k.p().active().unwrap().clone();
        let x = pn_media::open_video(&out, 0, Default::default()).unwrap();
        for n in [39i64, 40, 45, 51, 52] {
            let f = x.get(n).unwrap();
            let t = q.rate.from_frame(n);
            let i = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, t, &pn_render::RenderOpts::new(320, 180)).unwrap());
            let luma = |p: &[f32; 4]| { let [r, g, b] = [p[0], p[1], p[2]].map(|v| v.clamp(0.0, 1.0)); 16.0 + 219.0 * (0.2126 * r + 0.7152 * g + 0.0722 * b) as f64 };
            let shown = i.px.iter().map(luma).sum::<f64>() / i.px.len() as f64;
            let wide = !matches!(f.layout, pn_media::Layout::BiPlanar { bits: 8, .. });
            if let Ok(mean) = f.pb.map_read(0, |b, row| (0..180usize).flat_map(|y| (0..320usize).map(move |x| (x, y))).map(|(x, y)| if wide { u16::from_le_bytes([b[y * row + x * 2], b[y * row + x * 2 + 1]]) as f64 / 256.0 } else { b[y * row + x] as f64 }).sum::<f64>() / (320.0 * 180.0)) {
                if codec != "prores4444" {
                    assert_eq!((mean - shown).abs() < 2.0, (40..52).contains(&n), "{codec}: picture {n}: {mean:.1} and {shown:.1}");
                }
            }
        }
    }
}
fn sound(f: &Path) -> Vec<u8> {
    let c = pn_demux::open(f).unwrap();
    let t = c.tracks.iter().find(|t| t.kind == Kind::Audio).unwrap();
    t.samples.iter().flat_map(|s| c.reader.read_vec(s.offset, s.size as usize).unwrap()).collect()
}
/// What begins with a picture of its own and goes on with groups that need the one before them, as cameras write them: untouched, all of it is the recording, byte for byte, and
/// seen by others as that is; also cut with the blade. A head that is trimmed: of H.264 nothing begins anew, and it is said; of H.265 the next CRA does (b-mend21),
/// and what lies before it is made.
#[test]
fn open_groups_are_taken_over_behind_each_other() {
    const OPEN264: &[&str] = &["-c:v", "libx264", "-g", "10", "-keyint_min", "10", "-sc_threshold", "0", "-bf", "3", "-x264-params", "open-gop=1", "-qp", "14", "-pix_fmt", "yuv420p"];
    const OPEN265: &[&str] = &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "keyint=10:min-keyint=10:scenecut=0:open-gop=1:bframes=3:log-level=none:qp=14", "-tag:v", "hvc1", "-pix_fmt", "yuv420p10le"];
    for (name, coding, codec, ext) in [("avc", OPEN264, "h264", "mp4"), ("hevc", OPEN265, "hevc10", "mov")] {
        for blade in [false, true] {
            let Some((k, m)) = film(&format!("b-through-open-{name}-{blade}"), coding, ext, &[]) else { return };
            place(&k, &m[0].1, 0, 100);
            if blade {
                for at in ["7f", "35f", "36f"] {
                    k.ok("edit", json!({"op": "split", "at": at}));
                }
            }
            let out = k.dir.join(format!("out.{ext}"));
            let r = render(&k, &out, json!({"codec": codec, "passthrough": true, "audio": "none"}));
            assert_eq!((r["state"].as_str(), r["copied_frames"].as_u64()), (Some("done"), Some(100)), "{name}: {r}");
            assert!(coded(&out) == coded(&m[0].0), "{name}: other bytes");
            assert!(seen(&out) == seen(&m[0].0), "{name}: another program sees other pictures");
        }
        let Some((k, m)) = film(&format!("b-through-open-{name}-late"), coding, ext, &[]) else { return };
        place(&k, &m[0].1, 5, 100);
        let r = render(&k, &k.dir.join(format!("out.{ext}")), json!({"codec": codec, "passthrough": true, "audio": "none"}));
        let said = r["warnings"].to_string();
        if name == "avc" {
            assert!(r["copied_frames"].as_u64().unwrap_or(0) == 0 && said.contains("begins anew"), "{name}: {r}");
        } else {
            // (here is no encoder: what is not taken over whole ends with that)
            assert!(r["error"].as_str().unwrap_or("").contains(".parts-") && !said.contains("begins anew"), "{name}: {r}");
        }
    }
}
/// A recording that was cut and not touched is one; one that slips behind its cut, that is longer ago there, or that is changed there, is another.
#[test]
fn what_goes_on_behind_a_cut_is_one() {
    for what in ["nothing", "slipped", "another recording", "a grade on one of them", "a frame is gone"] {
        let Some((k, m)) = film(&format!("b-through-cut-{}", what.replace(' ', "-")), AVC, "mp4", &[]) else { return };
        place(&k, &m[0].1, 0, 100);
        k.ok("edit", json!({"op": "split", "at": "35f"}));
        k.ok("edit", json!({"op": "split", "at": "73f"}));
        let clips: Vec<String> = k.p().active().unwrap().video[0].clips.iter().map(|c| format!("clip:{}", c.id)).collect();
        match what {
            "slipped" => drop(k.ok("trim", json!({"op": "slip", "clip": clips[1], "delta": "1f"}))),
            "another recording" => {
                k.ok("edit", json!({"op": "delete", "clips": [clips[2]]}));
                place(&k, &m[1].1, 73, 100);
            }
            "a grade on one of them" => {
                let n = k.ok("grade_node", json!({"op": "add", "clip": clips[1]}))["node"].as_u64().unwrap();
                k.ok("param_set", json!({"target": format!("node:{}/{n}", &clips[1][5..]), "values": {"exposure": 0.5}}));
            }
            "a frame is gone" => drop(k.ok("edit", json!({"op": "ripple_delete", "clips": [clips[1]]}))),
            _ => {}
        }
        let r = render(&k, &k.dir.join("out.mp4"), json!({"codec": "h264", "passthrough": true, "audio": "none"}));
        // (here is no encoder: what is not taken over whole ends with that)
        let all = r["state"] == "done" && r["copied_frames"] == 100;
        assert_eq!(all, what == "nothing", "{what}: {r}");
        assert!(all || r["error"].as_str().is_some_and(|e| e.contains(".parts-")), "{what}: {r}");
    }
}
/// What is burned in for a moment, in the middle of a recording that was cut: the group of that moment is made, every other one is copied, and what is seen is the
/// timeline with the burn-in on its frames alone.
#[test]
#[ignore = "uses the hardware encoder"]
fn what_is_burned_in_for_a_moment_is_made_alone() {
    const OPEN265: &[&str] = &["-c:v", "libx265", "-preset", "ultrafast", "-x265-params", "keyint=10:min-keyint=10:scenecut=0:open-gop=1:bframes=3:log-level=none:qp=14", "-tag:v", "hvc1", "-pix_fmt", "yuv420p10le"];
    for (name, coding, codec, ext, copied) in [("pr", PR, "prores422_hq", "mov", 98u64), ("avc", AVC, "h264", "mp4", 90), ("hevc", HEVC, "hevc10", "mov", 90), ("open", OPEN265, "hevc10", "mov", 0)] {
        let Some((k, m)) = film(&format!("b-through-moment-{name}"), coding, ext, &[]) else { return };
        place(&k, &m[0].1, 0, 100);
        k.ok("edit", json!({"op": "split", "at": "35f"}));
        k.ok("edit", json!({"op": "split", "at": "73f"}));
        let id = k.ok("marker", json!({"op": "add", "at": "44f", "dur": "2f", "name": "look"}))["id"].clone();
        k.ok("marker", json!({"op": "annotate", "id": id, "shapes": [{"kind": "rectangle", "points": [[0.2, 0.2], [0.8, 0.8]], "color": "#ff0000", "width": 60}]}));
        let out = k.dir.join(format!("out.{ext}"));
        let r = render(&k, &out, json!({"codec": codec, "passthrough": true, "audio": "none", "quality": 0.9, "burn_annotations": true}));
        assert_eq!(r["state"], "done", "{name}: {r}");
        let (now, was) = (coded(&out), coded(&m[0].0));
        let (there, whole) = (seen(&out), seen(&m[0].0));
        assert_eq!((now.len(), there.len()), (100, 100), "{name}");
        // (of open groups what lies before the moment: none behind it begins anew)
        let n = r["copied_frames"].as_u64().unwrap();
        if name == "open" { assert!((30..=44).contains(&n), "{name}: {r}") } else { assert_eq!(n, copied, "{name}: {r}") }
        let kept: Vec<usize> = (0..100).filter(|i| now[*i] == was[*i]).collect();
        assert_eq!(kept.len() as u64, n, "{name}: {kept:?}");
        assert!(kept.iter().all(|i| there[*i] == whole[*i] && !(44..46).contains(i)), "{name}: another program sees other pictures");
        for n in [43i64, 44, 45, 46] {
            let f = pn_media::open_video(&out, 0, Default::default()).unwrap().get(n).unwrap();
            let g = pn_media::open_video(&m[0].0, 0, Default::default()).unwrap().get(n).unwrap();
            let luma = |f: &pn_media::VideoFrame| -> Vec<f64> {
                let wide = matches!(f.layout, pn_media::Layout::BiPlanar { bits, .. } if bits > 8);
                f.pb.map_read(0, |b, row| (0..180usize).flat_map(|y| (0..320usize).map(move |x| (x, y))).map(|(x, y)| if wide { u16::from_le_bytes([b[y * row + x * 2], b[y * row + x * 2 + 1]]) as f64 / 256.0 } else { b[y * row + x] as f64 }).collect()).unwrap()
            };
            let off = luma(&f).iter().zip(luma(&g)).map(|(a, b)| (a - b).abs()).sum::<f64>() / (320.0 * 180.0);
            assert_eq!(off > 3.0, (44..46).contains(&n), "{name}: picture {n} is {off:.2} from the recording");
        }
    }
}
