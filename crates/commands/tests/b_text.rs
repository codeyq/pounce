//! sub-cc-broadcast and sub-interop by command: closed captions in movies (taken over without an encoder, in MXF, as files), read again by `media_text`, checked
//! by `qc`, and the subtitle files of broadcasters.
mod common;
use common::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const AVC: &[&str] = &["-c:v", "libx264", "-g", "15", "-keyint_min", "15", "-sc_threshold", "0", "-bf", "2", "-x264-params", "open-gop=0", "-pix_fmt", "yuv420p", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709"];
fn recording(f: &Path) -> bool {
    let src = "testsrc2=size=320x180:rate=30000/1001,trim=end_frame=180,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709";
    Command::new("ffmpeg").args(["-v", "error", "-y", "-f", "lavfi", "-i", src, "-f", "lavfi", "-i", "sine=440:r=48000:d=6.006", "-c:a", "aac", "-shortest"]).args(AVC).args(["-threads", "4"]).arg(f).status().is_ok_and(|s| s.success())
}
const ONE: [(f64, f64, &str); 3] = [(1.5, 1.0, "¿Qué dice él?"), (2.5, 1.2, "Straight after it\na second line"), (4.2, 1.2, "The end")];
const TWO: [(f64, f64, &str); 1] = [(2.0, 2.0, "Otra lengua")];
/// A film of 29.97 with two subtitle tracks, over a recording or a picture that is made.
fn film(name: &str, media: bool) -> Option<Kit> {
    let k = empty(name);
    k.ok("project", json!({"op": "new", "name": "P", "rate": "29.97", "size": [320, 180]}));
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "29.97", "size": [320, 180]}));
    if media {
        let f = k.dir.join("a.mp4");
        if !recording(&f) {
            pn_base::skips::missing("ffmpeg");
            return None;
        }
        let id = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
        k.ok("place", json!({"source": {"media": id}, "mode": "append"}));
    } else {
        k.ok("place", json!({"source": {"kind": "generator", "generator": "ramp", "duration": 6}, "mode": "append"}));
    }
    let items = |v: &[(f64, f64, &str)]| v.iter().map(|(at, dur, t)| json!({"text": t, "start": at, "end": at + dur})).collect::<Vec<_>>();
    k.ok("subtitle", json!({"op": "add_many", "items": items(&ONE)}));
    k.ok("track", json!({"op": "add", "kind": "subtitle"}));
    k.ok("subtitle", json!({"op": "add_many", "track": "S2", "items": items(&TWO)}));
    k.ok("subtitle", json!({"op": "language", "track": "S1", "language": "en"}));
    k.ok("subtitle", json!({"op": "language", "track": "S2", "language": "es"}));
    Some(k)
}
fn render(k: &Kit, path: &Path, settings: Value) -> Value {
    let j = k.ok("render", json!({"op": "add", "path": path, "settings": settings}));
    let mut r = Value::Null;
    for _ in 0..20 {
        r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 15}));
        if ["done", "failed", "cancelled"].iter().any(|s| r["state"] == *s) {
            break;
        }
    }
    assert_eq!(r["state"], "done", "{r}");
    r
}
/// The texts of a stream, with their times in frames of 29.97.
fn cues(k: &Kit, id: &str, stream: usize) -> Vec<(i64, i64, String)> {
    let frame = |v: &Value| (v.as_f64().unwrap() * 30000.0 / 1001.0).round() as i64;
    k.ok("media_text", json!({"op": "cues", "id": id, "stream": stream}))["cues"].as_array().unwrap().iter().map(|c| (frame(&c["start"]), frame(&c["end"]), c["text"].as_str().unwrap().to_string())).collect()
}
fn want(v: &[(f64, f64, &str)]) -> Vec<(i64, i64, String)> {
    let frame = |s: f64| (s * 30000.0 / 1001.0).round() as i64;
    v.iter().map(|(at, dur, t)| (frame(*at), frame(at + dur), t.to_string())).collect()
}
fn same(got: &[(i64, i64, String)], want: &[(i64, i64, String)], name: &str) {
    assert!(got.len() == want.len() && got.iter().zip(want).all(|(g, w)| (g.0 - w.0).abs() <= 1 && (g.1 - w.1).abs() <= 1 && g.2 == w.2), "{name}: {got:?}\n{want:?}");
}
/// What the file of a job has is asked of the file: both languages, both standards, back on a timeline, and `qc` finds every text at its time.
fn proved(k: &Kit, path: &Path, job: &Value, kinds: &[&str]) {
    let id = k.ok("media_import", json!({"paths": [path]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let list = k.ok("media_text", json!({"op": "list", "id": id}));
    let found: Vec<&str> = list["subtitles"].as_array().unwrap_or_else(|| panic!("{list}")).iter().map(|s| s["codec"].as_str().unwrap()).collect();
    assert_eq!(found, kinds, "{list}");
    for (i, kind) in kinds.iter().enumerate() {
        same(&cues(k, &id, i), &if kind.ends_with('2') || kind.ends_with('3') { want(&TWO) } else { want(&ONE) }, kind);
    }
    let v = k.ok("qc", json!({"op": "verify", "path": path, "job": job}));
    let subs = v["checks"].as_array().unwrap_or_else(|| panic!("{v}")).iter().find(|c| c["check"] == "subtitles").unwrap_or_else(|| panic!("{v}"));
    assert_eq!(subs["ok"], true, "{subs}");
    k.ok("timeline", json!({"op": "create", "name": "Back", "rate": "29.97", "size": [320, 180]}));
    let r = k.ok("media_text", json!({"op": "subtitles", "id": id, "stream": 0, "offset": 0}));
    let q = k.app.project().active().unwrap().clone();
    assert_eq!(q.subs.iter().map(|t| t.clips.len()).sum::<usize>(), 3, "{r}");
}
/// A film that nothing has changed gets its captions without being encoded: every picture is the one that was recorded.
#[test]
fn captions_go_into_a_film_that_is_not_encoded() {
    let Some(k) = film("b-text-copy", true) else { return };
    for (ext, kinds) in [("mp4", pn_demux::texts::CAPTIONS), ("mkv", pn_demux::texts::CAPTIONS), ("mov", pn_demux::texts::CAPTIONS)] {
        let out = k.dir.join(format!("out.{ext}"));
        let t = k.app.project().active().unwrap().id;
        let r = render(&k, &out, json!({"codec": "h264", "passthrough": true, "audio": "aac", "embed_subtitles": true, "embed_as": "closed_captions", "burn_subtitles": false}));
        assert_eq!(r["copied_frames"], 180, "{r}");
        assert!(r["warnings"].as_array().is_none_or(|w| w.is_empty()), "{r}");
        let sums = |p: &Path| {
            let o = Command::new("ffmpeg").args(["-v", "error", "-i"]).arg(p).args(["-map", "0:v:0", "-f", "framemd5", "-"]).output().unwrap();
            String::from_utf8_lossy(&o.stdout).lines().filter(|l| !l.starts_with('#')).map(|l| l.rsplit(',').next().unwrap().trim().to_string()).collect::<Vec<_>>()
        };
        assert_eq!(sums(&out), sums(&k.dir.join("a.mp4")), "{ext}");
        proved(&k, &out, &r["job"], &kinds);
        k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{t}")}));
    }
}
/// MXF: pictures of the processor, sound, and the captions in ancillary data.
#[test]
fn captions_in_mxf_by_command() {
    let k = film("b-text-mxf", false).unwrap();
    let out = k.dir.join("out.mxf");
    let r = render(&k, &out, json!({"codec": "dnxhr_lb", "audio": "pcm24", "embed_subtitles": true, "embed_as": "closed_captions", "burn_subtitles": false}));
    proved(&k, &out, &r["job"], &pn_demux::texts::CAPTIONS);
}
/// What has no place for them, and letters that they do not have, are said before anything is written.
#[test]
fn what_cannot_be_is_said() {
    let k = film("b-text-no", false).unwrap();
    let ask = |set: Value, path: &str| {
        let mut s = json!({"embed_subtitles": true, "embed_as": "closed_captions"});
        s.as_object_mut().unwrap().extend(set.as_object().unwrap().clone());
        k.no("render", json!({"op": "add", "path": k.dir.join(path), "settings": s, "start": false}))
    };
    for (set, path, part) in [
        (json!({"codec": "av1"}), "a.mp4", "closed captions are of H.264"),
        (json!({"codec": "dnxhr_lb", "audio": "pcm24", "mxf_pattern": "op_atom"}), "a.mxf", "OP1a"),
        (json!({"codec": "h264", "rate": "15"}), "a.mp4", "23.976 to 60"),
    ] {
        let e = ask(set, path);
        assert!(e.contains(part), "{e}");
    }
    k.ok("subtitle", json!({"op": "set", "clips": [format!("clip:{}", k.app.project().active().unwrap().subs[0].clips[0].id)], "text": "你好，世界，这是一条很长的字幕，没有拉丁字母，它比其他的都长得多得多得多得多得多"}));
    k.ok("subtitle", json!({"op": "set", "clips": [format!("clip:{}", k.app.project().active().unwrap().subs[0].clips[1].id)], "text": "冰川"}));
    let e = ask(json!({"codec": "h264"}), "a.mp4");
    assert!(e.contains("Latin letters") && e.contains('你'), "{e}");
}
/// The subtitle files of broadcasters beside a render and by `interchange`, in the order and with the names that their formats have; each is read again.
#[test]
fn files_of_broadcasters() {
    let k = film("b-text-files", false).unwrap();
    for (format, ext) in [("scc", "scc"), ("stl", "stl"), ("imsc", "ttml"), ("ebutt", "xml"), ("ebuttd", "xml"), ("itt", "itt")] {
        let path: PathBuf = k.dir.join(format!("{format}.{ext}"));
        let r = k.ok("interchange", json!({"op": "export", "format": format, "path": path, "track": "S1"}));
        assert_eq!((r["format"].as_str(), r["count"].as_i64()), (Some(format), Some(3)), "{r}");
        assert!(r["warnings"].as_array().unwrap().is_empty(), "{format}: {r}");
        // (the language is that of the track)
        assert!(matches!(ext, "scc" | "stl") || std::fs::read_to_string(&path).unwrap().contains("xml:lang=\"en\""), "{format}");
        let i = k.ok("interchange", json!({"op": "import", "path": path, "name": format}));
        let q = k.app.project().active().unwrap().clone();
        let id = i["tracks"][0].as_u64().unwrap_or_else(|| panic!("{i}"));
        let t = q.track(id).unwrap();
        let got: Vec<(i64, i64, String)> = t.clips.iter().map(|c| (q.rate.to_frame_round(c.start), q.rate.to_frame_round(c.end()), c.gen_params.text("text").replace('’', "'"))).collect();
        same(&got, &want(&ONE), format);
        k.ok("history", json!({"op": "undo"}));
    }
    // a film of 23.976 whose broadcast counts in drop frame
    let path = k.dir.join("drop.scc");
    k.ok("interchange", json!({"op": "export", "path": path, "track": "S1", "drop_frame": true}));
    assert!(std::fs::read_to_string(&path).unwrap().contains("00:00:00;"));
    let e = k.no("interchange", json!({"op": "export", "path": k.dir.join("x.srt"), "track": "S1", "drop_frame": true}));
    assert!(e.contains("drop_frame"), "{e}");
    let out = k.dir.join("film.mxf");
    render(&k, &out, json!({"codec": "dnxhr_lb", "audio": "pcm24", "sidecar": "ebuttd", "burn_subtitles": false}));
    for l in ["en", "es"] {
        let text = std::fs::read_to_string(k.dir.join(format!("film.{l}.xml"))).unwrap();
        assert!(text.contains("urn:ebu:tt:distribution:2018-04") && text.contains(&format!("xml:lang=\"{l}\"")), "{text}");
    }
}
/// Pictures that are encoded: every frame has its captions, whatever order the encoder gives them back in; beside ProRes they are a track.
#[test]
#[ignore = "uses the hardware encoder"]
fn captions_in_pictures_that_are_encoded() {
    let k = film("b-text-encoded", false).unwrap();
    let t = k.app.project().active().unwrap().id;
    let all = &pn_demux::texts::CAPTIONS[..];
    for (codec, ext, kinds) in [("h264", "mp4", all), ("hevc10", "mov", all), ("hevc", "m3u8", all), ("prores422_lt", "mov", &all[..2])] {
        let out = k.dir.join(format!("{codec}.{ext}"));
        let r = render(&k, &out, json!({"codec": codec, "audio": "aac", "embed_subtitles": true, "embed_as": "closed_captions", "burn_subtitles": false}));
        if ext == "m3u8" {
            // (its pieces are MP4: FFmpeg reads the stream as players do)
            let one = k.dir.join("hls.mp4");
            assert!(Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(&out).args(["-c", "copy"]).arg(&one).status().unwrap().success());
            let id = k.ok("media_import", json!({"paths": [one]}))["imported"][0]["id"].as_str().unwrap().to_string();
            same(&cues(&k, &id, 0), &want(&ONE), "hls");
            continue;
        }
        proved(&k, &out, &r["job"], kinds);
        k.ok("timeline", json!({"op": "activate", "timeline": format!("timeline:{t}")}));
    }
}
