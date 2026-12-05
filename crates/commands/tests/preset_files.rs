//! out-presets: files against the table. The presets of sound, stems, pictures and animations are rendered and read by another program. Those of movies need
//! the hardware encoder (formats_movies.rs renders them when it may be used): here a file that another program made in software as the table says is taken
//! by `qc op=verify` for what the preset asks for, and one that departs from it is not, in the point in which it departs.
mod films;
mod preset_table;
use films::{Dir, ffmpeg, there};
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use preset_table::{CLIPS, MOVIES, PACKAGES, Row};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

const SR: usize = 48000;
struct Kit {
    app: Arc<App>,
    d: Dir,
    _home: pn_base::Home,
}
/// Five pictures of one grey and a second of a tone of −14 LUFS: 3840 x 2160, 5 frames a second.
fn kit(name: &str) -> Kit {
    let _home = pn_base::Home::new();
    let d = Dir::new(name);
    let x: Vec<f32> = (0..SR).flat_map(|i| [((i as f32 * 997.0 * std::f32::consts::TAU / SR as f32).sin() * 0.2); 2]).collect();
    pn_audio::offline::write_wav(&d.0.join("tone.wav"), SR as u32, 2, 24, &x).unwrap();
    let e = Engine::with(Document::new(Project { uuid: new_uuid(), next_id: 1000, ..Default::default() }));
    e.sound.set_silent();
    let k = Kit { app: App::new(e), d, _home };
    k.run("timeline", json!({"op": "create", "name": "T", "rate": "5", "size": [3840, 2160]}));
    k.run("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1"}, "mode": "append"}));
    let m = k.run("media_import", json!({"paths": [k.d.0.join("tone.wav")]}))["imported"][0]["id"].clone();
    k.run("place", json!({"source": {"media": m}, "mode": "overwrite", "at": 0, "track": "A1"}));
    k
}
impl Kit {
    fn call(&self, tool: &str, v: Value) -> Result<Value, String> {
        self.app.call(&Ctx::none(), tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn run(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    /// A job of this preset that is not started, and where its file goes.
    fn job(&self, id: &str, ext: &str) -> (Value, PathBuf) {
        let n = self.app.project().queue.len();
        let f = self.d.0.join(format!("{id}-{n}.{ext}"));
        let o = self.run("render", json!({"op": "add", "path": f, "preset": id, "start": false}));
        (o["job"].clone(), f)
    }
    fn render(&self, id: &str, ext: &str) -> (Value, PathBuf) {
        let f = self.d.0.join(format!("{id}.{ext}"));
        let o = self.run("render", json!({"op": "add", "path": f, "preset": id}));
        loop {
            let r = self.run("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
            if !matches!(r["state"].as_str(), Some("queued" | "running")) {
                assert_eq!(r["state"], "done", "{id}: {r}");
                return (o["job"].clone(), f);
            }
        }
    }
}
/// One stream of a file, as ffprobe reads it.
fn probe(f: &Path, kind: &str) -> Value {
    let o = Command::new("ffprobe").args(["-v", "error", "-of", "json", "-count_packets", "-select_streams", kind, "-show_streams"]).arg(f).output().unwrap();
    assert!(o.status.success(), "{}: {}", f.display(), String::from_utf8_lossy(&o.stderr));
    serde_json::from_slice::<Value>(&o.stdout).unwrap()["streams"][0].clone()
}
/// A movie as a row says, made in software; `change` goes over it.
fn software(k: &Kit, r: &Row, to: &Path, change: &[&str]) {
    let (_, _, codec, bits, chroma, w, h, _, _, [p, t, m], sound, sbits) = *r;
    let names = |n: u16| match n { 9 => "bt2020", 16 => "smpte2084", 18 => "arib-std-b67", _ => "bt709" };
    let m = if m == 9 { "bt2020nc" } else { "bt709" };
    let fmt = match (codec, bits, chroma) {
        ("prores_4444" | "prores_4444_xq", ..) => "yuv444p10le",
        (c, ..) if c.starts_with("prores") => "yuv422p10le",
        (_, 10, 422) => "yuv422p10le",
        (_, 10, _) => "yuv420p10le",
        _ => "yuv420p",
    };
    let vf = format!("setparams=color_primaries={}:color_trc={}:colorspace={m}:range=tv", names(p), names(t));
    let coder: &[&str] = match codec {
        "h264" => &["-c:v", "libx264", "-preset", "ultrafast", "-crf", "30"],
        "av1" => &["-c:v", "libsvtav1", "-preset", "12", "-crf", "50"],
        "vp9" => &["-c:v", "libvpx-vp9", "-deadline", "realtime", "-cpu-used", "8", "-crf", "50", "-b:v", "0"],
        "hevc" => &["-c:v", "libx265", "-preset", "ultrafast", "-crf", "30", "-tag:v", "hvc1", "-x265-params", "log-level=error:pools=2:frame-threads=1"],
        _ => &["-c:v", "prores_ks"],
    };
    let profile: &[&str] = match codec {
        "prores_422_proxy" => &["-profile:v", "0"],
        "prores_422_lt" => &["-profile:v", "1"],
        "prores_422" => &["-profile:v", "2"],
        "prores_422_hq" => &["-profile:v", "3"],
        "prores_4444" => &["-profile:v", "4"],
        "prores_4444_xq" => &["-profile:v", "5"],
        _ => &[],
    };
    let audio = match (sound, sbits) { ("opus", _) => "libopus", ("pcm", 16) => "pcm_s16le", ("pcm", _) => "pcm_s24le", _ => "aac" };
    let (src, wav, out) = (format!("color=c=gray:s={w}x{h}:r=5:d=1"), k.d.0.join("tone.wav").to_string_lossy().to_string(), to.to_string_lossy().to_string());
    let mut a: Vec<&str> = vec!["-f", "lavfi", "-i", &src, "-i", &wav, "-threads", "4", "-vf", &vf];
    a.extend(coder);
    a.extend(profile);
    a.extend(["-pix_fmt", fmt, "-c:a", audio, "-ar", "48000", "-ac", "2", "-b:a", "256k", "-movflags", "+faststart"]);
    if out.ends_with(".webm") {
        a.extend(["-cues_to_front", "1"])
    }
    if out.ends_with(".mov") {
        a.extend(["-timecode", "00:00:00:00"])
    }
    a.extend(change);
    a.push(&out);
    assert!(ffmpeg(&a), "{a:?}");
}
/// The checks that failed.
fn bad(o: &Value) -> Vec<String> {
    o["checks"].as_array().unwrap().iter().filter(|c| c["ok"] == false).map(|c| c["check"].as_str().unwrap().to_string()).collect()
}
/// The table has every preset of a movie, and every preset asks for what the table says.
#[test]
fn the_table_is_whole() {
    use pn_engine::export::{Kind, Mode, PRESETS, coding_of, preset, sound_of, tags_of};
    let q = Sequence { width: 3840, height: 2160, ..Default::default() };
    let p = Project::default();
    for x in PRESETS {
        let s = preset(x.id).unwrap();
        if s.kind != Kind::Movie {
            continue;
        }
        if s.mode == Mode::Individual {
            assert_eq!((x.id, coding_of(s.codec).0, s.handles), (CLIPS.0, CLIPS.1, CLIPS.3));
            continue;
        }
        if s.dcp.on() || s.dcp.imf() {
            let r = PACKAGES.iter().find(|r| r.0 == x.id).unwrap_or_else(|| panic!("{} is not in the table", x.id));
            // (a cinema plays JPEG 2000 whatever the codec of the job says)
            let coded = if s.dcp.on() { "jpeg2000" } else { coding_of(s.codec).0 };
            assert_eq!((if s.dcp.on() { "dcp" } else { "imf" }, coded, s.frame_size(&q)), (r.1, r.2, (r.3, r.4)), "{}", x.id);
            assert_eq!((s.rate.map_or(0, |r| r.num / r.den), sound_of(&s), s.sample_rate, s.audio_channels, s.loudness_lufs), (r.5 as i32, Some(("pcm", 24)), 48000, 0, None), "{}", x.id);
            continue;
        }
        let r = MOVIES.iter().find(|r| r.0 == x.id).unwrap_or_else(|| panic!("{} is not in the table", x.id));
        let (codec, bits, chroma) = coding_of(s.codec);
        assert_eq!((x.ext, codec, bits, chroma, s.frame_size(&q)), (r.1, r.2, r.3, r.4, (r.5, r.6)), "{}", x.id);
        assert_eq!((s.bitrate_mbps, s.loudness_lufs, tags_of(&p, &q, &s), sound_of(&s)), (r.7, r.8, r.9, Some((r.10, r.11))), "{}", x.id);
        assert_eq!((s.sample_rate, s.audio_channels, s.faststart, s.full_range), (48000, 2, true, false), "{}", x.id);
        assert!(r.8.is_none() || (s.true_peak + 1.0).abs() < 1e-9, "{}", x.id);
    }
    assert_eq!(MOVIES.len() + PACKAGES.len(), PRESETS.iter().filter(|x| preset(x.id).is_some_and(|s| s.kind == Kind::Movie && s.mode == Mode::Single)).count());
}
#[test]
fn a_file_as_the_table_says_is_taken() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = kit("taken");
    for r in MOVIES {
        // (H.265 with alpha is made by the hardware alone; an HLS as Pounce writes it by Pounce alone)
        if matches!(r.0, "alpha_hevc" | "hls_1080") {
            continue;
        }
        let (job, f) = k.job(r.0, r.1);
        software(&k, r, &f, &[]);
        let o = k.run("qc", json!({"op": "verify", "job": job}));
        assert!(o["pass"] == true, "{}: {:?}\n{o:#}", r.0, bad(&o));
        // it was compared with what stands in the table, and is that for another program too
        let want = |id: &str| o["checks"].as_array().unwrap().iter().find(|c| c["check"] == id).map(|c| c["expected"].clone()).unwrap_or_default();
        assert_eq!((want("size"), want("codec")["codec"].clone()), (json!([r.5, r.6]), json!(r.2)), "{}", r.0);
        assert_eq!((want("bit_rate").as_f64().unwrap_or(0.0), want("loudness")["lufs"].as_f64().filter(|_| r.8.is_some())), (r.7, r.8), "{}", r.0);
        assert_eq!((want("tags")["primaries"].clone(), want("tags")["transfer"].clone(), want("tags")["matrix"].clone()), (json!(r.9[0]), json!(r.9[1]), json!(r.9[2])), "{}", r.0);
        let v = probe(&f, "v:0");
        assert_eq!((v["width"].as_u64(), v["height"].as_u64(), v["nb_read_packets"].as_str()), (Some(r.5 as u64), Some(r.6 as u64), Some("5")), "{}", r.0);
        let _ = std::fs::remove_file(&f);
    }
}
#[test]
fn a_file_that_departs_is_not() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = kit("departs");
    let row = |id: &str| *MOVIES.iter().find(|r| r.0 == id).unwrap();
    for (id, change, says) in [
        ("youtube_1080", vec!["-vf", "scale=1280:720,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv"], "size"),
        ("youtube_1080", vec!["-c:v", "libx264", "-tag:v", "avc1", "-pix_fmt", "yuv420p"], "codec"),
        ("youtube_1080", vec!["-pix_fmt", "yuv420p"], "codec"),
        ("youtube_1080", vec!["-af", "volume=-4dB"], "loudness"),
        ("youtube_1080", vec!["-af", "volume=4dB"], "loudness"),
        ("youtube_1080", vec!["-an"], "sound"),
        ("youtube_1080", vec!["-ar", "44100"], "sound_format"),
        ("youtube_1080", vec!["-c:a", "libmp3lame"], "sound_codec"),
        ("youtube_1080", vec!["-movflags", "-faststart"], "fast_start"),
        ("youtube_1080", vec!["-r", "6"], "rate"),
        ("weibo", vec!["-vf", "noise=alls=90:allf=t,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv", "-crf", "4"], "bit_rate"),
        ("weibo", vec!["-pix_fmt", "yuv422p"], "codec"),
        ("square", vec!["-vf", "setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc:range=tv"], "tags"),
        ("prores_lt", vec!["-profile:v", "3"], "codec"),
        ("prores_lt", vec!["-c:a", "pcm_s24le"], "sound_codec"),
        ("prores_lt", vec!["-f", "mp4", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-profile:v", "high", "-c:a", "aac"], "container"),
        ("prores_lt", vec!["-timecode", "00:00:01:00"], "timecode"),
    ] {
        let r = row(id);
        let (job, f) = k.job(id, r.1);
        let _ = std::fs::remove_file(&f);
        software(&k, &r, &f, &change);
        let o = k.run("qc", json!({"op": "verify", "job": job, "path": f}));
        assert!(o["pass"] == false && bad(&o).iter().any(|b| b == says), "{id} {change:?}: {:?}", bad(&o));
        let _ = std::fs::remove_file(&f);
    }
}
/// Sound: what other programs read is what the preset says; stems are a file for the main output and one for every track.
#[test]
fn sound_presets() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = kit("sound");
    for (id, ext, codec, bits) in [("wav", "wav", "pcm_s24le", 24), ("wav_float", "wav", "pcm_f32le", 32), ("aiff", "aiff", "pcm_s24be", 24), ("m4a", "m4a", "aac", 0), ("alac", "m4a", "alac", 0), ("flac", "flac", "flac", 24)] {
        let (job, f) = k.render(id, ext);
        let a = probe(&f, "a:0");
        assert_eq!((a["codec_name"].as_str(), a["sample_rate"].as_str(), a["channels"].as_i64()), (Some(codec), Some("48000"), Some(2)), "{id}");
        let b = a["bits_per_raw_sample"].as_str().and_then(|b| b.parse().ok()).or(a["bits_per_sample"].as_i64()).unwrap_or(0);
        assert!(bits == 0 || b == bits, "{id}: {b} bits");
        let secs: f64 = a["duration"].as_str().unwrap().parse().unwrap();
        assert!((secs - 1.0).abs() < 0.03, "{id}: {secs} s");
        if id == "m4a" {
            let rate: f64 = a["bit_rate"].as_str().unwrap().parse().unwrap();
            assert!(rate <= 256_000.0 * 1.05, "{rate}");
        }
        let o = k.run("qc", json!({"op": "verify", "job": job}));
        assert!(o["pass"] == true, "{id}: {:?}\n{o:#}", bad(&o));
        // and it is the file of no other preset
        for other in ["wav", "wav_float", "aiff", "alac", "flac"].iter().filter(|x| **x != id) {
            let ext = if *other == "alac" { "m4a" } else if other.starts_with("wav") { "wav" } else { other };
            let (job, _) = k.job(other, ext);
            let o = k.run("qc", json!({"op": "verify", "job": job, "path": f}));
            let same = matches!((id, *other), ("wav", "aiff") | ("aiff", "wav"));
            assert!(o["pass"] == same, "{id} taken for {other}: {:?}", bad(&o));
        }
    }
    k.run("track", json!({"op": "set", "track": "A1", "values": {"name": "Voice"}}));
    let before: Vec<PathBuf> = std::fs::read_dir(&k.d.0).unwrap().flatten().map(|f| f.path()).collect();
    k.render("stems_wav", "wav");
    let new: Vec<PathBuf> = std::fs::read_dir(&k.d.0).unwrap().flatten().map(|f| f.path()).filter(|f| !before.contains(f)).collect();
    assert_eq!(new.len(), 2, "{new:?}");
    assert!(new.iter().any(|f| f.to_string_lossy().contains("Voice")) && new.iter().all(|f| probe(f, "a:0")["codec_name"] == "pcm_s24le"), "{new:?}");
}
/// Pictures and animations: as many as there should be, of the size, depth and rate that the preset says, with transparency where it says so.
#[test]
fn picture_presets() {
    if !there() {
        return pn_base::skips::missing("ffmpeg");
    }
    let k = kit("pictures");
    for (id, ext, codec, alpha, deep) in [("png16", "png", "png", false, 16), ("tiff16", "tif", "tiff", false, 16), ("dpx10", "dpx", "dpx", false, 10), ("exr_acescg", "exr", "exr", false, 32), ("alpha_png", "png", "png", true, 16), ("alpha_exr", "exr", "exr", true, 32)] {
        let dir = k.d.0.join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let o = k.run("render", json!({"op": "add", "path": dir.join(format!("f.{ext}")), "preset": id}));
        let r = k.run("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
        assert_eq!(r["state"], "done", "{id}: {r}");
        let mut v: Vec<PathBuf> = std::fs::read_dir(&dir).unwrap().flatten().map(|f| f.path()).collect();
        v.sort();
        assert_eq!(v.len(), 5, "{id}: {v:?}");
        for f in &v {
            let p = probe(f, "v:0");
            assert_eq!((p["codec_name"].as_str(), p["width"].as_u64(), p["height"].as_u64()), (Some(codec), Some(3840), Some(2160)), "{id}");
            let fmt = p["pix_fmt"].as_str().unwrap();
            let has = |w: &[&str]| w.iter().any(|x| fmt.contains(x));
            assert_eq!(has(&["rgba", "bgra", "gbrap", "ya"]), alpha, "{id}: {fmt}");
            assert!(match deep { 16 => has(&["48", "64", "16"]), 10 => has(&["10"]), _ => has(&["f32", "f16"]) }, "{id}: {fmt}");
        }
    }
    // a second at fifteen pictures, as wide as it says
    for (id, ext, codec, w) in [("gif_480", "gif", "gif", 480), ("webp_720", "webp", "webp", 720), ("apng_480", "png", "apng", 480)] {
        let (_, f) = k.render(id, ext);
        let x = pn_media::load_image(&f).unwrap();
        // (sizes are even, whatever the file could hold)
        assert_eq!((x.w, x.h), (w, (w * 9 / 16 + 1) & !1), "{id}");
        if codec != "webp" {
            let p = probe(&f, "v:0");
            assert_eq!((p["codec_name"].as_str(), p["width"].as_u64()), (Some(codec), Some(w as u64)), "{id}");
        }
        let m = pn_media::probe(&f).unwrap();
        // (pictures that are alike are one that stands longer)
        assert!(m.video[0].frames >= 1 && (m.duration.secs() - 1.0).abs() < 0.12, "{id}: {} pictures, {} s", m.video[0].frames, m.duration.secs());
    }
}
