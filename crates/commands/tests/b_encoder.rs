//! Settings of the encoder (out-encoder-advanced) as a job has them: what cannot be is said before anything is written, and the picture of pixels that
//! are not square is the same picture. (What the encoder makes of them is measured on files: `formats_movies`, ignored.)
mod common;
use common::*;
use pn_base::*;
use pn_engine::export::ExportSettings;
use pn_engine::framing::Framing;
use pn_render::{Plan, Quality, RenderOpts};
use serde_json::{Value, json};

fn film(name: &str, w: u32, h: u32) -> Kit {
    let k = empty(name);
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [w, h]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1", "params": {"color": [0.0, 0.0, 0.0, 1.0]}}, "mode": "append"}));
    k
}
#[test]
fn what_cannot_be_is_said() {
    let k = film("b-encoder-words", 1920, 1080);
    let wrong = |ext: &str, set: Value, words: &str| {
        let e = k.no("render", json!({"op": "add", "start": false, "path": k.dir.join(format!("x.{ext}")), "settings": set}));
        assert!(e.contains(words), "{set}: {e}");
    };
    wrong("mp4", json!({"codec": "h264", "rate_control": "constant"}), "bitrate_mbps");
    wrong("mov", json!({"codec": "prores422", "rate_control": "constant"}), "ProRes has bit rates of its own");
    wrong("mp4", json!({"codec": "hevc", "level": "4.1"}), "level is of H.264");
    wrong("mp4", json!({"codec": "hevc10", "profile": "main"}), "profile is of H.264");
    wrong("mp4", json!({"codec": "h264", "level": "3.1"}), "level 4.0 holds them");
    wrong("mp4", json!({"codec": "h264", "profile": "main", "level": "4.1", "bitrate_mbps": 60}), "60 Mb/s");
    wrong("mp4", json!({"codec": "h264", "profile": "extended"}), "extended");
    wrong("png", json!({"kind": "image_sequence", "pixel_aspect": 1.5}), "pixel_aspect is of movies");
    for set in [json!({"codec": "h264", "profile": "high", "level": "4.1", "rate_control": "constant", "bitrate_mbps": 20, "best_quality": true}), json!({"codec": "h264", "profile": "baseline", "level": "4.0"})] {
        k.ok("render", json!({"op": "add", "start": false, "path": k.dir.join("ok.mp4"), "settings": set}));
    }
    let q = k.app.engine.active().unwrap();
    // the size of what is written follows the pixels
    for (set, want) in [
        (json!({"pixel_aspect": 1.3333}), (1440, 1080)),
        (json!({"pixel_aspect": 2.0, "height": 540}), (480, 540)),
        (json!({"pixel_aspect": 1.3333, "width": 1440}), (1440, 1080)),
        (json!({"pixel_aspect": 1.0}), (1920, 1080)),
    ] {
        let s: ExportSettings = serde_json::from_value(set.clone()).unwrap();
        assert_eq!(s.frame_size(&q), want, "{set}");
    }
}
/// Two passes: what the encoder says is in the check of a job before anything is rendered, for the codec, the size and the rate that the job has; a job
/// that asks for what it refuses does not start, and nothing is written; an encoder that could not be asked is no error. (What this Mac says:
/// `what_this_mac_says_of_two_passes`, ignored.)
#[test]
fn two_passes_that_the_encoder_refuses_are_said() {
    use pn_media::{TwoPasses, VideoCodec, simulate_two_passes};
    let k = film("b-encoder-passes", 1920, 1080);
    let asked = std::sync::Arc::new(std::sync::Mutex::new(vec![]));
    let heard = asked.clone();
    simulate_two_passes(Some(Box::new(move |s| {
        heard.lock().unwrap().push((s.codec, s.width, s.height, s.rate.to_string(), s.bitrate));
        match s.codec {
            VideoCodec::Hevc10 => TwoPasses::Refuses("preparing the encoder: session malfunction (-17691)".into()),
            VideoCodec::Hevc => TwoPasses::NotAsked("the encoder is busy".into()),
            _ => TwoPasses::Takes,
        }
    })));
    let set = |codec: &str, two: bool| json!({"codec": codec, "bitrate_mbps": 8, "two_passes": two, "width": 1280, "height": 720, "rate": "50", "audio": "none"});
    let check = |codec: &str, two: bool| -> Value {
        k.ok("render", json!({"op": "set", "job": "job:0", "values": {"container": "mp4", "codec": codec, "bitrate_mbps": 8, "two_passes": two, "size": [1280, 720], "rate": "50", "audio": "none"}}));
        k.ok("render", json!({"op": "check", "job": "job:0"}))
    };
    let said = |c: &Value| -> Vec<(String, String)> { c["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "two_passes").map(|f| (f["level"].as_str().unwrap().to_string(), f["message"].as_str().unwrap().to_string())).collect() };
    let c = check("hevc10", true);
    let v = said(&c);
    assert!(v.len() == 1 && v[0].0 == "error" && c["ok"] == false, "{c}");
    for w in ["H.265 10 bit", "-17691", "two_passes off"] {
        assert!(v[0].1.contains(w), "{}", v[0].1);
    }
    assert!(asked.lock().unwrap().contains(&(VideoCodec::Hevc10, 1280, 720, "50".to_string(), 8_000_000)), "{:?}", asked.lock().unwrap());
    let c = check("hevc10", false);
    assert!(said(&c).is_empty() && c["ok"] == true, "one pass: {c}");
    let c = check("h264", true);
    assert!(said(&c).is_empty() && c["ok"] == true, "{c}");
    let c = check("hevc", true);
    let v = said(&c);
    assert!(v.len() == 1 && v[0].0 == "info" && v[0].1.contains("busy") && c["ok"] == true, "{c}");
    // it does not start, and by force it fails with the same reason
    let f = k.dir.join("x.mp4");
    let e = k.no("render", json!({"op": "add", "path": f, "settings": set("hevc10", true)}));
    assert!(e.contains("two passes of H.265 10 bit") && e.contains("-17691"), "{e}");
    let j = k.ok("render", json!({"op": "add", "path": f, "settings": set("hevc10", true), "force": true}));
    let r = k.ok("job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
    assert!(r["state"] == "failed" && r["error"].as_str().unwrap().contains("two passes of H.265 10 bit") && !f.exists(), "{r}");
    simulate_two_passes(None);
}
/// A constant rate, before: the check, the plan of a job and its answer say that flat passages take less in MP4 and MOV and that nothing is to take more; of
/// other jobs nothing is said, and the job is no less ready for it.
#[test]
fn what_a_constant_rate_is_in_a_file_is_said() {
    let k = film("b-encoder-constant", 1280, 720);
    let says = |t: &str| ["MP4 and MOV", "flat ones take less", "no passage is to take more than 12 Mb/s", "0.5 s"].iter().all(|w| t.contains(w));
    let set = |codec: &str, container: &str, control: &str| k.ok("render", json!({"op": "set", "job": "job:0", "values": {"container": container, "codec": codec, "bitrate_mbps": 12, "rate_control": control, "audio": "none"}}));
    let found = |c: &Value| -> Vec<(String, String)> { c["findings"].as_array().unwrap().iter().filter(|f| f["kind"] == "constant_rate").map(|f| (f["level"].as_str().unwrap().to_string(), f["message"].as_str().unwrap().to_string())).collect() };
    for (codec, container) in [("h264", "mp4"), ("hevc10", "mov")] {
        set(codec, container, "constant");
        let c = k.ok("render", json!({"op": "check", "job": "job:0"}));
        let v = found(&c);
        assert!(v.len() == 1 && v[0].0 == "info" && says(&v[0].1) && c["ok"] == true, "{c}");
        assert!(says(c["delivery"]["constant_rate"]["why"].as_str().unwrap()) && c["delivery"]["constant_rate"]["mbps"] == 12.0, "{c}");
        set(codec, container, "variable");
        let c = k.ok("render", json!({"op": "check", "job": "job:0"}));
        assert!(found(&c).is_empty() && c["delivery"]["constant_rate"].is_null(), "{c}");
    }
    // a job that is added, and its answer
    let f = k.dir.join("x.mp4");
    let j = k.ok("render", json!({"op": "add", "start": false, "path": f, "settings": {"codec": "h264", "bitrate_mbps": 12, "rate_control": "constant", "audio": "none"}}));
    assert!(says(j["delivery"]["constant_rate"]["why"].as_str().unwrap()), "{j}");
    let g = k.ok("job", json!({"op": "get", "job": j["job"]}));
    assert!(says(&g.to_string()), "{g}");
    // ProRes and pictures have none
    let v = k.ok("render", json!({"op": "validate", "path": k.dir.join("y.mov"), "settings": {"codec": "prores422"}}));
    assert!(v["delivery"]["constant_rate"].is_null(), "{v}");
}
/// A circle is a circle where it is seen: squeezed by the width of a pixel in what is written, for a frame of the same and of another shape.
#[test]
fn pixels_that_are_not_square() {
    let k = film("b-encoder-pixels", 1920, 1080);
    let f = k.dir.join("disc.png");
    let disc = |n: usize| if ((n % 540) as f32 - 269.5).hypot((n / 540) as f32 - 269.5) < 250.0 { [1.0, 1.0, 1.0, 1.0] } else { [0.0; 4] };
    pn_media::save_image(&f, &pn_media::Image { w: 540, h: 540, px: (0..540 * 540).map(disc).collect(), color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    k.ok("place", json!({"source": {"media": m, "duration": "1s"}, "at": 0, "track": "V2", "mode": "overwrite"}));
    let (p, q) = (k.app.project(), k.app.engine.active().unwrap());
    let shape = |set: Value, w: u32, h: u32| -> (f64, f64, [u32; 4]) {
        let mut s: ExportSettings = serde_json::from_value(set).unwrap();
        (s.width, s.height) = (w, h);
        let (fp, fq) = Framing::new(&p, &q, &s, w, h).at(Time::from_secs(0.4));
        let plan = Plan::build(&fp, &fq, Time::from_secs(0.4), &RenderOpts { quality: Quality::High, ..RenderOpts::new(w, h) });
        let i = pn_gpu::autorelease(|| k.app.engine.picture(&plan).unwrap().image);
        let on: Vec<(u32, u32)> = (0..i.px.len() as u32).filter(|n| i.px[*n as usize][1] > 0.5).map(|n| (n % i.w, n / i.w)).collect();
        let b = [on.iter().map(|p| p.0).min().unwrap(), on.iter().map(|p| p.1).min().unwrap(), on.iter().map(|p| p.0).max().unwrap() + 1, on.iter().map(|p| p.1).max().unwrap() + 1];
        ((b[2] - b[0]) as f64, (b[3] - b[1]) as f64, b)
    };
    let (w, h, _) = shape(json!({}), 1920, 1080);
    assert!((w / h - 1.0).abs() < 0.01, "{w} {h}");
    for (par, wide, tall) in [(4.0 / 3.0, 1440, 1080), (2.0, 960, 1080), (1.3333, 1920, 1080), (1.0, 1440, 1080)] {
        let (cw, ch, b) = shape(json!({"pixel_aspect": par}), wide, tall);
        assert!((cw * par / ch - 1.0).abs() < 0.015, "{par} {wide}x{tall}: {cw} by {ch}");
        // in the middle
        assert!((b[0] + b[2]).abs_diff(wide) <= 4 && (b[1] + b[3]).abs_diff(tall) <= 4, "{b:?}");
    }
}

/// `out-settings`: what a file, a codec or a sound cannot hold is refused with the reason and what would do, before anything is queued; what can be is taken.
#[test]
fn what_a_file_cannot_hold_is_said() {
    let k = film("b-encoder-holds", 1920, 1080);
    let jobs = |k: &Kit| k.ok("job", json!({"op": "list"}))["jobs"].to_string();
    let was = jobs(&k);
    for (name, set, words) in [
        ("x.avi", json!({}), "movies need a .mov, .mp4, .webm, .mkv, .m3u8 or .mxf file"),
        ("x.mp4", json!({"codec": "prores422"}), "ProRes needs a .mov file"),
        ("x.m4v", json!({"codec": "prores4444_xq"}), "ProRes needs a .mov file"),
        ("x.mp4", json!({"codec": "hevc10", "audio": "pcm24"}), "MP4 holds AAC or Apple Lossless; use a .mov file for PCM sound"),
        ("x.mp4", json!({"codec": "h264", "audio": "pcm16"}), "use a .mov file for PCM sound"),
        ("x.mp4", json!({"codec": "h264", "audio": "pcm32f"}), "use a .mov file for PCM sound"),
        ("x.mov", json!({"codec": "h264", "width": 4098, "height": 2160}), "H.264 encodes up to 4096 × 2304, not 4098 × 2160; use H.265 or ProRes"),
        ("x.mov", json!({"codec": "h264", "width": 2306, "height": 4096}), "H.264 encodes up to 4096 × 2304"),
        ("x.mov", json!({"codec": "hevc10", "width": 8194, "height": 4320}), "H.265 encodes up to 8192 × 4320, not 8194 × 4320; use ProRes"),
        ("x.mp4", json!({"codec": "hevc", "width": 4322, "height": 8192}), "H.265 encodes up to 8192 × 4320"),
        ("x.mov", json!({"codec": "hevc42210", "width": 8192, "height": 4322}), "H.265 encodes up to 8192 × 4320"),
        ("x.mov", json!({"codec": "hevc10", "audio": "aac", "sample_rate": 96000}), "AAC encodes up to 48 kHz; choose 48 kHz or PCM"),
        ("x.mov", json!({"codec": "prores422", "width": 8, "height": 1080}), "16"),
        ("x.mov", json!({"codec": "prores422", "width": 16386, "height": 1080}), "16384"),
        ("x.mov", json!({"codec": "prores422", "width": 641, "height": 361}), "odd; movies need even sizes"),
    ] {
        let e = k.no("render", json!({"op": "add", "start": false, "path": k.dir.join(name), "settings": set}));
        assert!(e.contains(words), "{name} {set}: {e}");
        assert_eq!(jobs(&k), was, "{name} {set}: something was queued");
    }
    // the same, one step less: taken
    for (name, set) in [
        ("a.mov", json!({"codec": "prores422", "audio": "pcm24"})),
        ("b.mp4", json!({"codec": "hevc10", "audio": "alac"})),
        ("c.mov", json!({"codec": "h264", "width": 4096, "height": 2304})),
        ("d.mov", json!({"codec": "hevc10", "width": 8192, "height": 4320})),
        ("e.mp4", json!({"codec": "hevc10", "audio": "aac", "sample_rate": 48000})),
        ("f.mov", json!({"codec": "prores422", "width": 16384, "height": 1080})),
    ] {
        k.ok("render", json!({"op": "add", "start": false, "path": k.dir.join(name), "settings": set}));
    }
}
