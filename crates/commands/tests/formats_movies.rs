//! Movies that need the hardware encoder (docs/WORKING.md: one at a time): run by hand, `cargo test -p pn-commands --test formats_movies -- --ignored
//! --test-threads 1`.
mod preset_table;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/formats").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn call(a: &App, tool: &str, v: Value) -> Value {
    a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
fn app() -> Arc<App> {
    App::new(Engine::with(Document::new(Project::default())))
}
fn render(a: &App, v: Value) -> Value {
    let j = call(a, "render", v);
    let end = std::time::Instant::now() + std::time::Duration::from_secs(120);
    loop {
        let r = call(a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        if !matches!(r["state"].as_str(), Some("queued" | "running")) {
            assert_eq!(r["state"], "done", "{r}");
            return r;
        }
        assert!(std::time::Instant::now() < end, "{r}");
    }
}
fn ffprobe(f: &Path, args: &[&str]) -> Option<Value> {
    let o = Command::new("ffprobe").args(["-v", "error", "-of", "json"]).args(args).arg(f).output().ok()?;
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice(&o.stdout).ok()
}
/// Transparency through ProRes 4444 and HEVC: on import it is what it was.
#[test]
#[ignore = "uses the hardware encoder"]
fn alpha_movies() {
    let d = dir("alpha-movie");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    call(&a, "color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
    let f = d.join("in.png");
    // alpha in steps from left to right
    let px = (0..640 * 360).map(|i| [0.6, 0.5, 0.4, (i % 640 / 80) as f32 / 7.0]).collect();
    pn_media::save_image(&f, &pn_media::Image { w: 640, h: 360, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    call(&a, "media_import", json!({"paths": [f]}));
    let m = a.engine.doc.snapshot().media.keys().next().copied().unwrap();
    call(&a, "place", json!({"source": {"media": format!("media:{m}"), "duration": "1"}, "mode": "append"}));
    for (name, set, tol) in [
        ("p.mov", json!({"codec": "prores4444", "audio": "none", "alpha": "straight"}), 0.004),
        ("q.mov", json!({"codec": "prores4444_xq", "audio": "none", "alpha": "premultiplied"}), 0.004),
        ("h.mov", json!({"codec": "hevc", "audio": "none", "alpha": "premultiplied", "bitrate_mbps": 10}), 0.02),
    ] {
        let out = d.join(name);
        render(&a, json!({"op": "add", "path": out, "settings": set}));
        let i = pn_media::probe(&out).unwrap();
        assert!(i.video[0].alpha && i.video[0].frames == 25, "{name}: {:?}", i.video[0]);
        let s = pn_media::open_video(&out, 0, Default::default()).unwrap();
        let f = s.get(12).unwrap();
        let eight = f.pb.format().to_be_bytes() == *b"v0a8";
        for k in 0..8usize {
            let v = f.pb.map_read(2, |b, row| if eight { b[180 * row + k * 80 + 40] as f64 / 255.0 } else { u16::from_le_bytes([b[180 * row + (k * 80 + 40) * 2], b[180 * row + (k * 80 + 40) * 2 + 1]]) as f64 / 65535.0 }).unwrap();
            assert!((v - k as f64 / 7.0).abs() < tol, "{name} step {k}: {v}");
        }
        // the same picture again over black as the timeline shows it
        let b = app();
        call(&b, "media_import", json!({"paths": [out]}));
        let m = b.engine.doc.snapshot().media.keys().next().copied().unwrap();
        call(&b, "color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
        call(&b, "timeline", json!({"op": "from_media", "name": "x", "media": [format!("media:{m}")]}));
        let still = |x: &App, n: &str| {
            let o = d.join(n);
            render(x, json!({"op": "add", "path": o, "settings": {"kind": "still", "image_format": "png16"}}));
            pn_media::load_image(&o).unwrap()
        };
        let (x, y) = (still(&a, &format!("{name}.a.png")), still(&b, &format!("{name}.b.png")));
        for k in 0..8usize {
            let at = 180 * 640 + k * 80 + 40;
            let off = (0..3).map(|c| (x.px[at][c] - y.px[at][c]).abs()).fold(0.0, f32::max);
            assert!(off < 0.02, "{name} step {k}: {:?} {:?}", x.px[at], y.px[at]);
        }
    }
}
/// Chapters, cover, texts, several audio streams and HDR10 values: what a probe finds is what was asked for.
#[test]
#[ignore = "uses the hardware encoder"]
fn what_a_movie_says_about_itself() {
    let d = dir("tags");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    call(&a, "project_settings", json!({"op": "set", "values": {"start_timecode": "01:00:00:00"}}));
    for (k, hz) in [(0usize, 400.0f32), (1, 900.0)] {
        let f = d.join(format!("tone{k}.wav"));
        let s: Vec<f32> = (0..48000 * 4).flat_map(|i| [(i as f32 * hz * std::f32::consts::TAU / 48000.0).sin() * 0.25; 2]).collect();
        pn_audio::offline::write_wav(&f, 48000, 2, 24, &s).unwrap();
        let r = call(&a, "media_import", json!({"paths": [f]}));
        call(&a, "place", json!({"source": {"media": r["imported"][0]["id"]}, "mode": "overwrite", "audio_track": format!("A{}", k + 1), "at": 0}));
    }
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "4"}, "mode": "overwrite", "track": "V1", "at": 0}));
    for (t, n) in [(0.0, "Intro"), (1.0, "冰川"), (3.0, "End")] {
        call(&a, "marker", json!({"op": "add", "at": t, "name": "a note", "role": "chapter", "title": n}));
    }
    call(&a, "marker", json!({"op": "add", "at": 2.0, "name": "no chapter"}));
    let cover = d.join("cover.png");
    pn_media::save_image(&cover, &pn_media::Image { w: 64, h: 64, px: vec![[1.0, 0.0, 0.0, 1.0]; 4096], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    for ext in ["mov", "mp4"] {
        let out = d.join(format!("m.{ext}"));
        render(&a, json!({"op": "add", "path": out, "settings": {"codec": "hevc10", "bitrate_mbps": 5, "audio": "aac", "audio_tracks": "main_and_tracks", "chapters": true, "cover": cover, "color_space": "pq", "max_cll": 800, "max_fall": 300, "master_max": 2000, "master_min": 0.005, "metadata": [["title", "Iceland"], ["artist", "P"], ["copyright", "© 2026"]]}}));
        let i = pn_media::probe(&out).unwrap();
        let t = &i.video[0].tags;
        assert_eq!((t.max_cll, t.max_fall, t.master_max), (800.0, 300.0, 2000.0), "{t:?}");
        assert!((t.master_min - 0.005).abs() < 1e-4);
        assert_eq!(i.audio.len(), 3, "{:?}", i.audio);
        assert_eq!(i.start_tc, Some(90_000));
        // every stream is the sound it says: the mix has both tones, the tracks one each
        for (k, want) in [(1u32, 400.0), (2, 900.0)] {
            let x = pn_media::open_audio(&out, k, 48000).unwrap();
            x.wait_ready(x.frames()).unwrap();
            let mut v = vec![0f32; 96000 * 2];
            x.read(24000, &mut v);
            let n = v.chunks(2).map(|f| f[0]).collect::<Vec<_>>().windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
            assert!((n as f64 / 2.0 - want).abs() < 3.0, "stream {k}: {n}");
        }
        let Some(p) = ffprobe(&out, &["-show_chapters", "-show_format", "-show_streams"]) else { continue };
        let ch: Vec<(String, String)> = p["chapters"].as_array().unwrap().iter().map(|c| (c["start_time"].as_str().unwrap().to_string(), c["tags"]["title"].as_str().unwrap_or("").to_string())).collect();
        assert_eq!(ch, [("0.000000", "Intro"), ("1.000000", "冰川"), ("3.000000", "End")].map(|(a, b)| (a.to_string(), b.to_string())), "{ext}");
        let tags = &p["format"]["tags"];
        let tag = |k: &str| tags[k].as_str().or(tags[format!("com.apple.quicktime.{k}")].as_str());
        assert_eq!((tag("title"), tag("artist"), tag("copyright")), (Some("Iceland"), Some("P"), Some("© 2026")), "{tags}");
        let audio: Vec<&Value> = p["streams"].as_array().unwrap().iter().filter(|s| s["codec_type"] == "audio").collect();
        assert_eq!(audio.len(), 3);
        assert_eq!((audio[0]["disposition"]["default"].as_i64(), audio[1]["disposition"]["default"].as_i64()), (Some(1), Some(0)), "{ext}");
        assert!(audio[1]["tags"].to_string().contains("A1"), "{}", audio[1]["tags"]);
        let art = p["streams"].as_array().unwrap().iter().any(|s| s["disposition"]["attached_pic"] == 1);
        assert!(art, "{ext}: no cover");
    }
}
/// One small file for every platform preset: what the probe says is what the table says.
#[test]
#[ignore = "uses the hardware encoder"]
fn platform_presets() {
    let d = dir("platforms");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "5", "size": [3840, 2160]}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "1"}, "mode": "append"}));
    let tone: Vec<f32> = (0..48000).flat_map(|i| [((i as f32 * 997.0 * std::f32::consts::TAU / 48000.0).sin() * 0.1); 2]).collect();
    pn_audio::offline::write_wav(&d.join("tone.wav"), 48000, 2, 24, &tone).unwrap();
    let m = call(&a, "media_import", json!({"paths": [d.join("tone.wav")]}))["imported"][0]["id"].clone();
    call(&a, "place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "track": "A1"}));
    for (id, ext, codec, bits, chroma, w, h, mbps, lufs, tags, sound, sbits) in preset_table::MOVIES {
        let out = d.join(format!("{id}.{ext}"));
        let r = render(&a, json!({"op": "add", "path": out, "preset": id}));
        // decoded again, against the job
        let v = call(&a, "qc", json!({"op": "verify", "job": r["job"].clone(), "path": out}));
        assert!(v["pass"] == true, "{id}: {v:#}");
        // and read from the table by hand
        let m = pn_media::probe(&out).unwrap();
        let (x, y) = (&m.video[0], &m.audio[0]);
        assert_eq!((x.codec.as_str(), x.width, x.height, x.frames), (*codec, *w, *h, 5), "{id}");
        assert!(*bits == 0 || (x.bit_depth, x.chroma) == (*bits, *chroma), "{id}: {} {}", x.bit_depth, x.chroma);
        assert_eq!([x.tags.primaries, x.tags.transfer, x.tags.matrix], *tags, "{id}");
        assert!(*mbps == 0.0 || x.bitrate <= mbps * 1.25e6, "{id}: {} Mb/s", x.bitrate / 1e6);
        assert_eq!((y.codec.as_str(), y.sample_rate, y.channels), (*sound, 48000, 2), "{id}");
        assert!(*sbits == 0 || y.bit_depth == *sbits, "{id}");
        if let Some(l) = lufs {
            let i = v["file"]["lufs"].as_f64().unwrap();
            assert!((i - l).abs() <= 1.0, "{id}: {i} LUFS");
        }
        // another program counts as many pictures
        if let Some(p) = ffprobe(&out, &["-count_packets", "-select_streams", "v:0", "-show_entries", "stream=nb_read_packets,width,height"]) {
            assert_eq!((p["streams"][0]["nb_read_packets"].as_str(), p["streams"][0]["width"].as_u64()), (Some("5"), Some(*w as u64)), "{id}: {p}");
        }
        let _ = std::fs::remove_file(&out);
    }
}
/// A HEIC sequence has as many pictures as were asked for, at their times, and they look as rendered.
#[test]
#[ignore = "uses the hardware encoder"]
fn heic_sequence() {
    let d = dir("heics");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "1"}, "mode": "append"}));
    let set = |f: &str| json!({"kind": "animation", "animation": f, "rate": "10", "loops": 2, "width": 160, "height": 90});
    let (h, g) = (d.join("a.heics"), d.join("a.png"));
    let r = render(&a, json!({"op": "add", "path": h, "settings": set("heics")}));
    assert_eq!(r["frames_done"], 10, "{r}");
    render(&a, json!({"op": "add", "path": g, "settings": set("apng")}));
    let (x, y) = (pn_media::load_image(&h).unwrap(), pn_media::load_image(&g).unwrap());
    assert_eq!((x.w, x.h), (160, 90));
    let off = x.px.iter().zip(&y.px).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).abs()).sum::<f32>() / 3.0).sum::<f32>() / x.px.len() as f32;
    assert!(off < 0.02, "{off}");
    let p = ffprobe(&h, &["-count_packets", "-show_entries", "stream=nb_read_packets,codec_name,duration"]);
    println!("heics: {} bytes, mean difference {off:.4}, {p:?}", std::fs::metadata(&h).unwrap().len());
}
/// A movie with the mix and a stream for every track, bus or role: how many, their names and languages, and each is what it is as a file.
#[test]
#[ignore = "uses the hardware encoder"]
fn streams_of_a_movie() {
    let d = dir("streams-movie");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180], "audio_tracks": 3}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
    for (i, (name, hz)) in [("Dialogue", 300.0f32), ("BGM", 700.0), ("SFX", 1100.0)].into_iter().enumerate() {
        let f = d.join(format!("t{i}.wav"));
        let s: Vec<f32> = (0..96_000).flat_map(|n| [(n as f32 * hz * std::f32::consts::TAU / 48_000.0).sin() * 0.15; 2]).collect();
        pn_audio::offline::write_wav(&f, 48_000, 2, 24, &s).unwrap();
        let m = call(&a, "media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        call(&a, "place", json!({"source": {"media": m}, "mode": "overwrite", "audio_track": format!("A{}", i + 1), "at": 0}));
        call(&a, "track", json!({"op": "set", "track": format!("A{}", i + 1), "values": {"name": name}}));
    }
    call(&a, "audio_bus", json!({"op": "add", "name": "Voices", "sources": ["A1"]}));
    for (how, names) in [("main_and_tracks", vec!["", "Dialogue", "BGM", "SFX"]), ("main_and_buses", vec!["", "Voices"]), ("main_and_roles", vec!["", "dialogue", "music", "sfx"]), ("tracks", vec!["Dialogue", "BGM", "SFX"])] {
        for (ext, codec, audio) in [("mov", "prores422_proxy", "pcm24"), ("mp4", "h264", "aac")] {
            let says: Vec<String> = names.iter().enumerate().map(|(i, n)| format!("{}{}", if n.is_empty() { String::new() } else { format!("{n}=") }, ["eng", "zho", "jpn", "fra"][i])).collect();
            let set = json!({"codec": codec, "audio": audio, "audio_tracks": how, "audio_languages": says.join(", ")});
            let f = d.join(format!("{how}.{ext}"));
            render(&a, json!({"op": "add", "path": f, "settings": set}));
            let i = pn_media::probe(&f).unwrap();
            let got: Vec<String> = i.audio.iter().map(|s| s.language.clone()).collect();
            assert_eq!(got, &["eng", "zho", "jpn", "fra"][..names.len()], "{how}.{ext}");
            if let Some(v) = ffprobe(&f, &["-show_entries", "stream=codec_type:stream_tags=language,handler_name", "-select_streams", "a"]) {
                let s = v["streams"].as_array().unwrap();
                assert_eq!(s.len(), names.len(), "{v}");
                for (x, n) in s.iter().zip(&names).filter(|x| !x.1.is_empty()) {
                    assert_eq!(x["tags"]["handler_name"].as_str(), Some(*n), "{v}");
                }
            }
            // each is the file of its own
            let w = d.join(format!("{how}-{ext}")).join("s.wav");
            std::fs::create_dir_all(w.parent().unwrap()).unwrap();
            render(&a, json!({"op": "add", "path": w, "settings": {"kind": "audio_only", "audio": "pcm24", "audio_tracks": how}}));
            for (k, n) in names.iter().enumerate() {
                let file = if n.is_empty() { w.clone() } else { w.with_file_name(format!("s - {n}.wav")) };
                let read = |f: &Path, stream: u32| {
                    let x = pn_media::open_audio(f, stream, 48_000).unwrap();
                    x.wait_ready(x.frames()).unwrap();
                    let mut v = vec![0f32; 95_000 * 2];
                    x.read(0, &mut v);
                    v
                };
                let (x, y) = (read(&f, k as u32), read(&file, 0));
                let off = x.iter().zip(&y).skip(4800).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
                assert!(off < if ext == "mov" { 1e-6 } else { 0.02 }, "{how}.{ext} {n}: {off}");
            }
        }
    }
}
/// Every variant of a timeline is a movie that is what its job is to be, verified by decoding it again.
#[test]
#[ignore = "uses the hardware encoder"]
fn variants_are_verified() {
    let d = dir("variants-movie");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "Master", "rate": "25", "size": [1280, 720]}));
    for g in ["gradient", "grid", "ramp"] {
        call(&a, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}));
    }
    for v in [json!({"shape": "9:16"}), json!({"shape": "1:1"}), json!({"secs": 4}), json!({"size": [640, 360]})] {
        let mut v = v;
        v["op"] = json!("create");
        call(&a, "variant", v);
    }
    for (preset, set) in [(None, json!({"codec": "h264", "bitrate_mbps": 8})), (None, json!({"codec": "prores422_proxy", "audio": "pcm16"})), (Some("review_720"), json!({}))] {
        let out = d.join(format!("{}", preset.unwrap_or(set["codec"].as_str().unwrap_or("x"))));
        let mut r = json!({"op": "render", "folder": out, "settings": set, "start": false});
        if let Some(p) = preset {
            r["preset"] = json!(p);
        }
        let o = call(&a, "variant", r);
        let jobs = o["jobs"].as_array().unwrap().clone();
        assert_eq!(jobs.len(), 4);
        for j in jobs {
            call(&a, "render", json!({"op": "start", "job": j["job"]}));
            let r = call(&a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
            assert_eq!(r["state"], "done", "{r}");
            let v = call(&a, "qc", json!({"op": "verify", "path": j["path"], "job": j["job"]}));
            assert_eq!(v["pass"], true, "{}: {v}", j["name"]);
        }
    }
}
/// Profile, level, B-frames, pixel aspect and range of a movie are what its job says, in the bitstream.
#[test]
#[ignore = "uses the hardware encoder"]
fn encoder_fields_of_a_movie() {
    let d = dir("encoder-movie");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
    for g in ["noise", "gradient", "zone_plate", "noise"] {
        call(&a, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}));
    }
    let made = |name: &str, set: Value| -> PathBuf {
        let f = d.join(name);
        render(&a, json!({"op": "add", "path": f, "settings": set}));
        f
    };
    let video = |f: &Path| ffprobe(f, &["-show_entries", "stream=profile,level,has_b_frames,sample_aspect_ratio,color_range,width,height", "-select_streams", "v"]).map(|v| v["streams"][0].clone());
    for (i, (profile, level, want)) in [("baseline", "3.1", "Constrained Baseline"), ("main", "4.0", "Main"), ("high", "5.1", "High"), ("auto", "auto", "High")].into_iter().enumerate() {
        let f = made(&format!("p{i}.mp4"), json!({"codec": "h264", "profile": profile, "level": level, "bitrate_mbps": 8}));
        let Some(v) = video(&f) else { return };
        let got = v["profile"].as_str().unwrap_or("");
        assert!(got == want || profile == "baseline" && got == "Baseline", "{profile}: {v}");
        if level != "auto" {
            assert_eq!(v["level"].as_f64().map(|l| l / 10.0), level.parse().ok(), "{v}");
        }
        assert_eq!(v["has_b_frames"].as_i64() == Some(0), profile == "baseline", "{v}");
    }
    for (i, (par, size, want)) in [(4.0 / 3.0, [960, 720], "4:3"), (2.0, [640, 720], "2:1"), (0.909_090_9, [1408, 720], "10:11")].into_iter().enumerate() {
        for (ext, codec) in [("mp4", "h264"), ("mp4", "hevc10"), ("mov", "prores422")] {
            let f = made(&format!("a{i}-{codec}.{ext}"), json!({"codec": codec, "pixel_aspect": par, "width": size[0], "height": size[1], "audio": "none"}));
            let v = video(&f).unwrap();
            assert_eq!(v["sample_aspect_ratio"].as_str(), Some(want), "{codec}: {v}");
            assert!((pn_media::probe(&f).unwrap().video[0].par - par).abs() < 1e-3, "{codec}");
        }
    }
    for full in [false, true] {
        let v = video(&made(&format!("r{full}.mp4"), json!({"codec": "hevc10", "full_range": full, "audio": "none"}))).unwrap();
        assert_eq!(v["color_range"].as_str(), Some(if full { "pc" } else { "tv" }), "{v}");
    }
}
/// Bits of the pictures in every second of the stream, Mb, in the order of decoding.
fn seconds(f: &Path, fps: usize) -> Vec<f64> {
    let v = ffprobe(f, &["-show_entries", "packet=dts_time,size", "-select_streams", "v"]).unwrap();
    let mut p: Vec<(f64, f64)> = v["packets"].as_array().unwrap().iter().map(|p| (p["dts_time"].as_str().unwrap().parse().unwrap(), p["size"].as_str().unwrap().parse::<f64>().unwrap() * 8.0 / 1e6)).collect();
    p.sort_by(|a, b| a.0.total_cmp(&b.0));
    p.chunks(fps).map(|c| c.iter().map(|x| x.1).sum()).collect()
}
/// A constant rate, as MP4 and MOV can hold one, at ten megabits: no second of noise and of flat pictures takes more than 1.3 times the rate, the encoder is never farther
/// ahead of it than its buffer of half a second, and noise takes it (its mean). A flat second takes less: these files hold no stuffing, and nothing is
/// asked of it. At two megabits the encoder goes over it, as far as it was measured, and the job says so. H.264, H.265 of 8 and 10 bits; whole for another
/// program; the job says of the file what the file is.
#[test]
#[ignore = "uses the hardware encoder"]
fn a_constant_rate_is_that_of_every_second() {
    let d = dir("constant-movie");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
    for g in ["noise", "gradient", "zone_plate", "noise"] {
        call(&a, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "2"}, "mode": "append"}));
    }
    let mut bad = vec![];
    for (codec, ext) in [("h264", "mp4"), ("h264", "mov"), ("hevc", "mp4"), ("hevc10", "mp4"), ("hevc10", "mov")] {
        for mbit in [2.0, 10.0] {
            let f = d.join(format!("c-{codec}-{mbit}.{ext}"));
            let r = render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "bitrate_mbps": mbit, "rate_control": "constant", "audio": "none"}}));
            let s = seconds(&f, 25);
            let noise = (s[0] + s[1] + s[6] + s[7]) / 4.0 / mbit;
            let of = |k: &str| r["rate"][k].as_f64().unwrap_or(f64::NAN);
            println!("constant {codec} {ext} {mbit}: {s:.2?}, noise {noise:.3} of the rate, {}", r["rate"]);
            let o = std::process::Command::new("ffmpeg").args(["-v", "error", "-xerror", "-i"]).arg(&f).args(["-f", "null", "-"]).output();
            assert!(o.is_ok_and(|o| o.status.success() && o.stderr.is_empty()), "{codec} {ext}: not whole");
            assert_eq!(pn_media::probe(&f).unwrap().video[0].frames, 200, "{codec} {ext}");
            // (a rate that is not held is said)
            assert!(buffered_said(&r, of("ahead")), "{r}");
            // what the job says is what another program reads
            let (least, most) = s.iter().fold((f64::INFINITY, 0.0f64), |m, x| (m.0.min(*x), m.1.max(*x)));
            assert!((of("least") - least).abs() < 0.01 * mbit && (of("most") - most).abs() < 0.01 * mbit, "{codec} {ext}: {} and {s:.2?}", r["rate"]);
            // at ten megabits it is kept. At two, a tenth of a bit for a pixel of noise, it is kept on the whole; where something else begins the encoder is up to a second and a half (H.264), up to one
            // (H.265) ahead of it, differently from run to run (measured, macOS 27): the job says so
            let held = s.iter().all(|m| m / mbit < 1.3) && (0.85..1.25).contains(&noise) && of("ahead") <= pn_media::AHEAD * 1.05;
            let most_ahead = if codec == "h264" { 1.8 } else { 1.2 };
            let mean = s.iter().sum::<f64>() / s.len() as f64 / mbit;
            if if mbit > 5.0 { !held } else { mean > 1.1 || of("ahead") > most_ahead } {
                bad.push(format!("{codec} {ext} {mbit}: {s:.2?}, noise {noise:.3}, {}", r["rate"]));
            }
        }
        let f = d.join(format!("v-{codec}.{ext}"));
        render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "bitrate_mbps": 10, "audio": "none"}}));
        println!("variable {codec} {ext}: {:.2?}", seconds(&f, 25));
        // the mode of quality is another file of the same rate
        let f = d.join(format!("q-{codec}.{ext}"));
        render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "bitrate_mbps": 10, "best_quality": true, "audio": "none"}}));
        let q = seconds(&f, 25);
        println!("highest quality {codec} {ext}: {q:.2?}");
        assert!(q.iter().sum::<f64>() < 8.0 * 13.0, "{q:.2?}");
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A job that went over its constant rate says so, and one that did not does not.
fn buffered_said(r: &Value, ahead: f64) -> bool {
    let said = r["warnings"].as_array().is_some_and(|w| w.iter().any(|w| w.as_str().is_some_and(|w| w.contains("over the constant rate"))));
    said == (ahead > pn_media::AHEAD * 1.05)
}
/// Patches of known light: in an HDR movie each is as bright as it was, to a hundredth, with the tags of BT.2020 and what a display is told.
#[test]
#[ignore = "uses the hardware encoder"]
fn patches_of_an_hdr_movie() {
    let d = dir("hdr-patches");
    const NITS: [f64; 8] = [5.0, 10.0, 50.0, 100.0, 203.0, 400.0, 800.0, 1000.0];
    for (space, transfer) in [("pq", "smpte2084"), ("hlg", "arib-std-b67")] {
        let s = pn_color::space(space);
        let a = app();
        call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
        call(&a, "color_manage", json!({"op": "set", "values": {"output": space, "peak_nits": 1000}}));
        let f = d.join(format!("{space}.png"));
        // light of the scene of HLG: the code values count there
        let code = |n: f64| if space == "pq" { s.tf.encode(n / pn_color::HDR_WHITE_NITS) as f32 } else { (0.1 + 0.8 * n / 1000.0) as f32 };
        let px = (0..1280 * 720).map(|i| { let v = code(NITS[i % 1280 / 160]); [v, v, v, 1.0] }).collect();
        pn_media::save_image(&f, &pn_media::Image { w: 1280, h: 720, px, color_space: space.into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
        let m = call(&a, "media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        call(&a, "media_set", json!({"op": "set", "ids": [m], "values": {"color_space": space}}));
        call(&a, "place", json!({"source": {"media": m, "duration": "1s"}, "mode": "append"}));
        for (codec, ext) in [("hevc10", "mp4"), ("prores4444", "mov")] {
            let out = d.join(format!("{space}-{codec}.{ext}"));
            render(&a, json!({"op": "add", "path": out, "settings": {"codec": codec, "quality": 0.95, "audio": "none", "max_cll": 1000, "max_fall": 300, "master_max": 1000, "master_min": 0.005}}));
            let i = pn_media::probe(&out).unwrap();
            assert_eq!(i.color_space, space, "{codec}");
            if let Some(v) = ffprobe(&out, &["-show_entries", "stream=color_primaries,color_transfer,color_space,pix_fmt", "-select_streams", "v"]) {
                let v = &v["streams"][0];
                assert_eq!((v["color_primaries"].as_str(), v["color_transfer"].as_str(), v["color_space"].as_str()), (Some("bt2020"), Some(transfer), Some("bt2020nc")), "{codec}: {v}");
            }
            if space == "pq" {
                let t = &i.video[0].tags;
                assert_eq!((t.max_cll, t.max_fall, t.master_max), (1000.0, 300.0, 1000.0), "{codec}: {t:?}");
            }
            let x = pn_media::open_video(&out, 0, Default::default()).unwrap().get(12).unwrap();
            for (k, n) in NITS.into_iter().enumerate() {
                // the luma in the middle of a patch, video range of 10 bits in the upper bits of 16
                let y = x
                    .pb
                    .map_read(0, |b, row| {
                        let v: Vec<f64> = (340..380).flat_map(|y| (k * 160 + 60..k * 160 + 100).map(move |x| (x, y))).map(|(x, y)| u16::from_le_bytes([b[y * row + x * 2], b[y * row + x * 2 + 1]]) as f64).collect();
                        v.iter().sum::<f64>() / v.len() as f64
                    })
                    .unwrap();
                let v = (y / 64.0 - 64.0) / 876.0;
                let (got, want) = if space == "pq" { (s.tf.decode(v) * pn_color::HDR_WHITE_NITS, n) } else { (v, code(n) as f64) };
                assert!((got / want - 1.0).abs() < 0.01, "{space} {codec}: {got:.3} instead of {want:.3}");
            }
        }
    }
}
/// A movie of two encoders is the movie of one: as many pictures, each in its place and the same picture, the same sound, whole for another program. On a
/// Mac with several engines it is made at least 1.6 times as fast (says the numbers of every Mac).
#[test]
#[ignore = "uses the hardware encoder"]
fn movies_of_several_encoders() {
    let d = dir("parallel-movie");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    for _ in 0..4 {
        call(&a, "place", json!({"source": {"kind": "generator", "generator": "timecode", "duration": "10"}, "mode": "append"}));
    }
    for (codec, ext) in [("hevc10", "mp4"), ("h264", "mp4"), ("prores422", "mov")] {
        let mut made = vec![];
        for parallel in ["off", "2"] {
            let f = d.join(format!("{codec}-{parallel}.{ext}"));
            let t = std::time::Instant::now();
            render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "bitrate_mbps": if codec == "prores422" { 0 } else { 20 }, "audio": "none", "parallel": parallel}}));
            println!("{codec} {parallel}: {:.1} s of {} engines", t.elapsed().as_secs_f64(), pn_media::engines());
            made.push((f, t.elapsed()));
        }
        if pn_media::engines() > 1 {
            assert!(made[0].1.as_secs_f64() / made[1].1.as_secs_f64() >= 1.6, "{codec}");
        }
        let o = std::process::Command::new("ffmpeg").args(["-v", "error", "-xerror", "-i"]).arg(&made[1].0).args(["-f", "null", "-"]).output();
        assert!(o.is_ok_and(|o| o.status.success() && o.stderr.is_empty()), "{codec}: not whole");
        let (x, y) = (pn_media::open_video(&made[0].0, 0, Default::default()).unwrap(), pn_media::open_video(&made[1].0, 0, Default::default()).unwrap());
        assert_eq!((x.frame_count(), y.frame_count()), (1000, 1000), "{codec}");
        for n in [0i64, 1, 124, 125, 249, 250, 251, 499, 500, 501, 749, 750, 999] {
            let luma = |v: &std::sync::Arc<dyn pn_media::VideoSource>| {
                let f = v.get(n).unwrap();
                assert!(!f.concealed && f.index == n, "{codec}: {n}");
                let wide = matches!(f.layout, pn_media::Layout::BiPlanar { bits, .. } if bits > 8);
                f.pb.map_read(0, |b, row| (0..1080usize).step_by(8).flat_map(|y| (0..1920usize).step_by(8).map(move |x| (x, y))).map(|(x, y)| if wide { b[y * row + x * 2 + 1] } else { b[y * row + x] } as f64).collect::<Vec<f64>>()).unwrap()
            };
            let (a, b) = (luma(&x), luma(&y));
            let far = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).sum::<f64>() / a.len() as f64;
            assert!(far < 1.5, "{codec}: picture {n} is another one ({far})");
        }
    }
}
/// Two passes of an average bit rate, of a film that is easy first and hard then: whole for another program, every picture in its place, as large as was asked
/// for, and not farther from what was rendered than one pass is. A codec whose encoder takes none is told in the check, its job does not start and nothing is
/// written; one of them takes two passes on this Mac.
#[test]
#[ignore = "uses the hardware encoder"]
fn movies_of_two_passes() {
    let d = dir("two-passes");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1920, 1080]}));
    for g in ["smpte_bars", "noise", "timecode", "noise"] {
        call(&a, "place", json!({"source": {"kind": "generator", "generator": g, "duration": "8"}, "mode": "append"}));
    }
    let mut takes = vec![];
    for (codec, ext) in [("hevc10", "mp4"), ("hevc", "mp4"), ("h264", "mov")] {
        let set = json!({"codec": codec, "bitrate_mbps": 8, "two_passes": true});
        call(&a, "render", json!({"op": "set", "job": "job:0", "values": {"container": ext, "codec": codec, "bitrate_mbps": 8, "two_passes": true}}));
        let c = call(&a, "render", json!({"op": "check", "job": "job:0"}));
        let said: Vec<&Value> = c["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "two_passes").collect();
        println!("{codec}: {said:?}");
        if let Some(no) = said.first() {
            assert!(no["level"] == "error" && c["ok"] == false, "{c}");
            let f = d.join(format!("{codec}-no.{ext}"));
            let e = a.call(&Ctx::none(), "render", json!({"op": "add", "path": f, "settings": set})).err().map(|e| format!("{e:#}")).unwrap_or_default();
            assert!(e.contains("two passes") && !f.exists(), "{e}");
            continue;
        }
        takes.push(codec);
        let mut far = vec![];
        for two in [false, true] {
            let f = d.join(format!("{codec}-{two}.{ext}"));
            let t = std::time::Instant::now();
            render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "bitrate_mbps": 8, "two_passes": two}}));
            let size = std::fs::metadata(&f).unwrap().len();
            println!("{codec} two passes {two}: {:.1} s, {size} bytes", t.elapsed().as_secs_f64());
            assert!((size as f64 * 8.0 / 32.0) < 8.3e6 * 1.15, "{codec} {two}: {size} bytes");
            let o = std::process::Command::new("ffmpeg").args(["-v", "error", "-xerror", "-i"]).arg(&f).args(["-f", "null", "-"]).output();
            assert!(o.is_ok_and(|o| o.status.success() && o.stderr.is_empty()), "{codec} {two}: not whole");
            let v = pn_media::open_video(&f, 0, Default::default()).unwrap();
            assert_eq!(v.frame_count(), 800, "{codec} {two}");
            // against what is shown
            let q = a.engine.active().unwrap();
            let mut sum = 0.0;
            for n in [0i64, 100, 199, 200, 201, 300, 399, 400, 401, 500, 600, 601, 700, 799] {
                let x = v.get(n).unwrap();
                assert!(!x.concealed && x.index == n, "{codec} {two}: {n}");
                let wide = matches!(x.layout, pn_media::Layout::BiPlanar { bits, .. } if bits > 8);
                let i = pn_gpu::autorelease(|| a.engine.render_frame(&q, pn_base::FrameRate::new(25, 1).from_frame(n), &pn_render::RenderOpts::new(1920, 1080)).unwrap());
                let luma: Vec<f64> = x.pb.map_read(0, |b, row| (0..1080usize).step_by(8).flat_map(|y| (0..1920usize).step_by(8).map(move |x| (x, y))).map(|(x, y)| if wide { b[y * row + x * 2 + 1] as f64 } else { b[y * row + x] as f64 }).collect()).unwrap();
                let want = (0..1080usize).step_by(8).flat_map(|y| (0..1920usize).step_by(8).map(move |x| y * 1920 + x)).map(|k| i.px[k]).map(|p| 16.0 + 219.0 * (0.2126 * p[0] + 0.7152 * p[1] + 0.0722 * p[2]) as f64);
                sum += luma.iter().zip(want).map(|(a, b)| (a - b).powi(2)).sum::<f64>() / luma.len() as f64;
            }
            far.push(sum / 14.0);
        }
        println!("{codec}: mean square error of one pass {:.3}, of two {:.3}", far[0], far[1]);
        assert!(far[1] < far[0] * 1.05, "{codec}: {far:?}");
    }
    assert!(!takes.is_empty(), "no encoder of this Mac takes two passes");
}
