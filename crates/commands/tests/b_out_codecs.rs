//! AV1, VP9, WebM, MKV and HLS from the render queue (out-av1, out-webm): what a job asks for is what other programs find, and what cannot be is told before
//! anything is rendered. The processor encodes: no hardware encoder is asked.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use serde_json::{Value, json};
use std::path::Path;
use std::process::Command;

/// Moving pictures and a sound that is like itself nowhere else (a tone alone would lie at many places as well).
fn film(k: &Kit, rate: FrameRate) -> bool {
    let sound = "aevalsrc='0.3*sin(2*PI*(300*t+180*t*t))|0.3*sin(2*PI*(300*t+180*t*t))':d=10:s=48000";
    let Some(mov) = fixture("chirp.mov", &["-f", "lavfi", "-i", "testsrc2=size=320x180:rate=25,trim=end_frame=250", "-f", "lavfi", "-i", sound, "-c:v", "prores_ks", "-profile:v", "1", "-c:a", "pcm_s16le"]) else { return false };
    let mut p = Project::default();
    p.active_sequence = edit::new_sequence(&mut p, "T", rate, 320, 180, 1, 1).unwrap();
    k.app.engine.doc.reset(p);
    let m = k.ok("media_import", json!({"paths": [mov]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": m, "duration": "40f"}, "mode": "overwrite", "at": "0"}));
    true
}
fn says(f: &Path, what: &str) -> String {
    let o = Command::new("ffprobe").args(["-v", "error", "-show_entries", what, "-of", "default=nw=1"]).arg(f).output().unwrap();
    String::from_utf8_lossy(&o.stdout).into_owned()
}
fn render(k: &Kit, to: &Path, set: Value) -> Value {
    let j = k.ok("render", json!({"op": "add", "path": to, "settings": set}));
    let mut r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    r["job"] = j["job"].clone();
    r
}
#[test]
fn a_job_of_every_codec_and_container() {
    let k = empty("b-out-codecs");
    if !film(&k, FrameRate::new(25, 1)) {
        return pn_base::skips::missing("ffmpeg");
    }
    for (name, set, picture, fmt, sound) in [
        ("a.mp4", json!({"codec": "av1", "audio": "aac"}), "av1", "yuv420p", "aac"),
        ("b.mp4", json!({"codec": "av1_10", "audio": "opus", "quality": 0.6}), "av1", "yuv420p10le", "opus"),
        ("c.webm", json!({"codec": "av1_10", "audio": "opus", "bitrate_mbps": 2}), "av1", "yuv420p10le", "opus"),
        ("d.webm", json!({"codec": "vp9", "audio": "opus"}), "vp9", "yuv420p", "opus"),
        ("e.webm", json!({"codec": "vp9_10", "audio": "opus", "color_space": "pq", "peak_nits": 1000}), "vp9", "yuv420p10le", "opus"),
        ("f.mkv", json!({"codec": "av1", "audio": "pcm24"}), "av1", "yuv420p", "pcm_s24le"),
        ("g.mkv", json!({"codec": "vp9", "audio": "none"}), "vp9", "yuv420p", ""),
        ("h.m3u8", json!({"codec": "av1", "audio": "aac"}), "av1", "yuv420p", "aac"),
    ] {
        let f = k.dir.join(name);
        let r = render(&k, &f, set.clone());
        assert_eq!(r["state"], "done", "{name}: {r}");
        let v = says(&f, "stream=codec_name,pix_fmt,width,height,r_frame_rate,nb_read_frames");
        assert!(v.contains(&format!("codec_name={picture}")) && v.contains(&format!("pix_fmt={fmt}")) && v.contains("width=320") && v.contains("r_frame_rate=25/1"), "{name}: {v}");
        assert_eq!(v.contains("codec_name=aac") || v.contains("codec_name=opus") || v.contains("codec_name=pcm"), !sound.is_empty(), "{name}: {v}");
        assert!(sound.is_empty() || v.contains(&format!("codec_name={sound}")), "{name}: {v}");
        let o = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-count_frames", "-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"]).arg(&f).output().unwrap();
        // (a list of lists may name the same stream twice)
        assert!(String::from_utf8_lossy(&o.stdout).split_whitespace().all(|n| n.trim_end_matches(',') == "40") && !o.stdout.is_empty(), "{name}: {o:?}");
        if name == "e.webm" {
            let v = says(&f, "stream=color_transfer,color_primaries,color_space");
            assert!(v.contains("smpte2084") && v.contains("bt2020"), "{v}");
        }
        if name == "h.m3u8" {
            let list = std::fs::read_to_string(k.dir.join("h.hls/playlist.m3u8")).unwrap();
            let sum: f64 = list.lines().filter_map(|l| l.strip_prefix("#EXTINF:")?.trim_end_matches(',').parse::<f64>().ok()).sum();
            assert!((sum - 1.6).abs() < 1e-6, "{sum}: {list}");
            // it is what the job asked for
            let o = k.ok("qc", json!({"op": "verify", "path": f, "job": r["job"]}));
            assert!(o["pass"] == true, "{o:#}");
            // once more to the same place
            let j = k.ok("render", json!({"op": "add", "path": f, "values": {"codec": "av1", "audio": "aac", "collision": "replace"}}));
            let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
            assert_eq!(r["state"], "done", "{r}");
            assert!(!k.dir.join("h 2.hls").exists());
            // and nothing else was left beside it
            let left: Vec<String> = std::fs::read_dir(&k.dir).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains("hls")).collect();
            assert_eq!(left, ["h.hls"]);
        }
        // what was made is what was asked for, as the program itself finds
        if name != "h.m3u8" {
            let o = k.ok("qc", json!({"op": "verify", "path": f, "job": r["job"]}));
            assert!(o["pass"] == true, "{name}: {o:#}");
            let c = k.ok("media_import", json!({"paths": [f]}));
            let id = c["imported"][0]["id"].as_str().unwrap().to_string();
            let m = k.ok("media_get", json!({"ids": [id], "fields": ["streams"]}));
            assert!(m.to_string().contains(&format!("\"codec\":\"{picture}\"")), "{name}: {m}");
        }
    }
}
/// The picture of a render of AV1 and VP9 is that of the timeline.
#[test]
fn the_picture_is_the_timelines() {
    pictures("b-out-codecs-picture", &[("p.mp4", json!({"codec": "av1_10", "audio": "none", "quality": 0.95})), ("q.webm", json!({"codec": "vp9", "audio": "none", "quality": 0.95}))]);
}
/// What the hardware encodes, with pictures that are shown in another order than they are coded in, in Matroska and as HLS. Four small encodes: run by hand.
#[test]
#[ignore = "uses the hardware encoder"]
fn hardware_into_mkv_and_hls() {
    pictures(
        "b-out-codecs-hardware",
        &[
            ("h.mkv", json!({"codec": "h264", "audio": "aac", "bitrate_mbps": 8, "b_frames": true})),
            ("i.mkv", json!({"codec": "hevc10", "audio": "opus", "bitrate_mbps": 8, "b_frames": true})),
            ("j.m3u8", json!({"codec": "h264", "audio": "aac", "bitrate_mbps": 8, "b_frames": true, "gop_secs": 1})),
            ("k.m3u8", json!({"codec": "hevc10", "audio": "aac", "bitrate_mbps": 8, "gop_secs": 1})),
        ],
    );
}
fn pictures(dir: &str, jobs: &[(&str, Value)]) {
    let k = empty(dir);
    if !film(&k, FrameRate::new(25, 1)) {
        return pn_base::skips::missing("ffmpeg");
    }
    for (name, set) in jobs {
        let f = k.dir.join(name);
        let r = render(&k, &f, set.clone());
        assert_eq!(r["state"], "done", "{name}: {r}");
        let times = Command::new("ffprobe").args(["-v", "error", "-select_streams", "v:0", "-show_entries", "frame=pts_time", "-of", "csv=p=0"]).arg(&f).output().unwrap();
        let times: Vec<f64> = String::from_utf8_lossy(&times.stdout).split_whitespace().filter_map(|t| t.trim_end_matches(',').parse().ok()).collect();
        assert!(times.len() == 40 && times.iter().enumerate().all(|(i, t)| (t - times[0] - i as f64 / 25.0).abs() < 0.0011), "{name}: {times:?}");
        let q = k.app.engine.active().unwrap();
        let o = pn_render::RenderOpts { quality: pn_render::Quality::High, ..pn_render::RenderOpts::new(q.width, q.height) };
        for at in [0i64, 13, 39] {
            let want = pn_gpu::autorelease(|| k.app.engine.render_frame(&q, q.rate.from_frame(at), &o).unwrap());
            let png = k.dir.join(format!("{name}-{at}.png"));
            assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&f).args(["-vf", &format!("select=eq(n\\,{at}),scale=in_color_matrix=bt709:in_range=tv"), "-frames:v", "1", "-pix_fmt", "rgb24"]).arg(&png).status().unwrap().success());
            let got = pn_media::load_image(&png).unwrap();
            assert_eq!((got.w, got.h), (want.w, want.h));
            let far = got.px.iter().zip(&want.px).map(|(a, b)| (0..3).map(|c| (a[c] - b[c].clamp(0.0, 1.0)).abs()).sum::<f32>() / 3.0).sum::<f32>() / got.px.len() as f32;
            assert!(far < 0.02, "{name} {at}: {far}");
        }
    }
}
#[test]
fn what_cannot_be_is_told_first() {
    let k = empty("b-out-codecs-told");
    if !film(&k, FrameRate::new(25, 1)) {
        return pn_base::skips::missing("ffmpeg");
    }
    for (name, set, words) in [
        ("a.webm", json!({"codec": "h264", "audio": "opus"}), "AV1 and VP9"),
        ("a.webm", json!({"codec": "av1", "audio": "aac"}), "Opus"),
        ("a.mov", json!({"codec": "av1"}), ".mp4, .webm and .mkv"),
        ("a.mkv", json!({"codec": "prores422"}), ".mov"),
        ("a.m3u8", json!({"codec": "vp9"}), "HLS"),
        ("a.mp4", json!({"codec": "av1", "audio": "opus", "sample_rate": 44100}), "48 kHz"),
        ("a.mp4", json!({"codec": "vp9", "two_passes": true, "bitrate_mbps": 4}), "two passes"),
        ("a.mp4", json!({"codec": "av1", "profile": "high"}), "AV1 and VP9 have the profile"),
        ("a.webm", json!({"codec": "vp9", "audio": "opus", "alpha": "straight"}), "alpha"),
        ("a.avi", json!({"codec": "av1"}), ".webm"),
        ("a.webm", json!({"codec": "vp9", "audio": "opus", "embed_subtitles": true}), "sidecar"),
        ("a.m3u8", json!({"codec": "av1", "audio": "aac", "embed_subtitles": true}), "sidecar"),
    ] {
        let e = k.no("render", json!({"op": "add", "path": k.dir.join(name), "settings": set, "start": false}));
        assert!(e.contains(words), "{name} {set}: {e}");
    }
}
/// Matroska holds the subtitles as tracks in their languages, with the times of the render.
#[test]
fn subtitles_inside_mkv() {
    let k = empty("b-out-codecs-subs");
    if !film(&k, FrameRate::new(25, 1)) {
        return pn_base::skips::missing("ffmpeg");
    }
    k.ok("subtitle", json!({"op": "add_many", "items": [{"text": "一", "start": 0.2, "end": 0.6}, {"text": "二\n行", "start": 0.6, "end": 1.2}]}));
    k.ok("subtitle", json!({"op": "language", "track": "S1", "language": "zh-Hans"}));
    let f = k.dir.join("s.mkv");
    let r = render(&k, &f, json!({"codec": "av1", "audio": "opus", "embed_subtitles": true, "burn_subtitles": false}));
    assert_eq!(r["state"], "done", "{r}");
    let t = |s: f64| Time::from_secs(s);
    assert_eq!(pn_media::cues(&f, 0).unwrap(), [(t(0.2), t(0.6), "一".to_string()), (t(0.6), t(1.2), "二\n行".to_string())]);
    let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(&f).args(["-copyts", "-map", "0:s:0", "-f", "srt", "-"]).output().unwrap();
    let srt = String::from_utf8_lossy(&o.stdout);
    assert!(srt.contains("00:00:00,200 --> 00:00:00,600\n一") && srt.contains("00:00:00,600 --> 00:00:01,200\n二\n行"), "{srt}");
    let tongues = says(&f, "stream_tags=language");
    assert!(tongues.contains("language=chi") && !tongues.contains("eng"), "{tongues}");
    assert_eq!(pn_media::words(&f).unwrap().streams.iter().map(|s| s.language.as_str()).collect::<Vec<_>>(), ["zh-Hans"]);
}
/// The presets that name them can be begun, and say what they are.
#[test]
fn presets_of_them() {
    let k = empty("b-out-codecs-presets");
    if !film(&k, FrameRate::new(25, 1)) {
        return pn_base::skips::missing("ffmpeg");
    }
    for (id, ext) in [("av1_10", "mp4"), ("webm_vp9", "webm"), ("hls_1080", "m3u8")] {
        let r = k.ok("render", json!({"op": "add", "preset": id, "start": false}));
        assert!(r["path"].as_str().unwrap().ends_with(&format!(".{ext}")), "{id}: {r}");
    }
}
