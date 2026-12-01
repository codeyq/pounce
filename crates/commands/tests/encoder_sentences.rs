//! Sentences of `out-h264`, `out-hevc`, `out-prores`, `out-settings`, `out-color-tags`, `cm-data-levels`, `media-proxy` and `mcp-jobs` that only the hardware
//! encoder can answer (docs/WORKING.md: one at a time): run by hand, `cargo test -p pn-commands --test encoder_sentences -- --ignored --test-threads 1`.
//! What another program says of a file is ffmpeg's and ffprobe's: without them a test is red, it says nothing otherwise.
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::{Image, ImageFormat};
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn dir(name: &str) -> PathBuf {
    let d = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/encoder-sentences").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d.canonicalize().unwrap()
}
fn call(a: &App, tool: &str, v: Value) -> Value {
    a.call(&Ctx::none(), tool, v).unwrap_or_else(|e| panic!("{tool}: {e:#}")).json
}
fn app() -> Arc<App> {
    App::new(Engine::with(Document::new(Project { uuid: new_uuid(), ..Default::default() })))
}
fn render(a: &App, v: Value) -> Value {
    let j = call(a, "render", v);
    let end = Instant::now() + Duration::from_secs(180);
    loop {
        let r = call(a, "job", json!({"op": "wait", "job": j["job"], "timeout": 25}));
        if !matches!(r["state"].as_str(), Some("queued" | "running")) {
            assert_eq!(r["state"], "done", "{r}");
            return r;
        }
        assert!(Instant::now() < end, "{r}");
    }
}
fn tool(name: &str, args: &[&str]) -> std::process::Output {
    let o = Command::new(name).args(args).output().unwrap_or_else(|e| panic!("{name}: {e}"));
    assert!(o.status.success(), "{name} {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    o
}
fn ffprobe(f: &Path, show: &str) -> Value {
    let o = tool("ffprobe", &["-v", "error", "-of", "json", "-select_streams", "v", "-show_entries", show, f.to_str().unwrap()]);
    serde_json::from_slice(&o.stdout).unwrap()
}
/// Bits of the picture a second, by its packets.
fn mbps(f: &Path, secs: f64) -> f64 {
    let v = ffprobe(f, "packet=size");
    v["packets"].as_array().unwrap().iter().map(|p| p["size"].as_str().unwrap().parse::<f64>().unwrap()).sum::<f64>() * 8.0 / 1e6 / secs
}
/// The picture of every frame as 16 bit RGB, by ffmpeg.
fn frames(f: &Path, matrix: &str, w: usize, h: usize) -> Vec<Vec<u16>> {
    let o = tool("ffmpeg", &["-v", "error", "-i", f.to_str().unwrap(), "-vf", &format!("scale=in_color_matrix={matrix}:flags=accurate_rnd+full_chroma_int"), "-f", "rawvideo", "-pix_fmt", "rgb48le", "-"]);
    let all: Vec<u16> = o.stdout.chunks_exact(2).map(|b| u16::from_le_bytes([b[0], b[1]])).collect();
    assert_eq!(all.len() % (w * h * 3), 0, "{}", f.display());
    all.chunks(w * h * 3).map(<[u16]>::to_vec).collect()
}
fn psnr(a: &[u16], b: &[f32]) -> f64 {
    let e: f64 = a.iter().zip(b).map(|(x, y)| (*x as f64 / 65535.0 - *y as f64).powi(2)).sum::<f64>() / a.len() as f64;
    -10.0 * e.max(1e-12).log10()
}
/// A picture as cameras see one: soft shapes over twelve octaves, the finer the weaker (a spectrum of 1/f^1.2), saturation low, nothing at the ends.
fn scenery(w: usize, h: usize) -> Image {
    let mut px = vec![[0f32, 0., 0., 1.]; w * h];
    let mut seed = 7u64;
    let mut rnd = || {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        (seed >> 33) as f32 / (1u64 << 31) as f32
    };
    let waves: Vec<[f32; 6]> = (0..48).map(|k| {
        let f = 1.5f32 * 1.16f32.powi(k);
        let a = rnd() * std::f32::consts::TAU;
        [f * a.cos(), f * a.sin(), rnd() * std::f32::consts::TAU, 0.11 / f.powf(0.6), rnd() - 0.5, rnd() - 0.5]
    }).collect();
    for (i, p) in px.iter_mut().enumerate() {
        let (x, y) = ((i % w) as f32 / w as f32, (i / w) as f32 / w as f32);
        let (mut l, mut u, mut v) = (0.42f32, 0.0f32, 0.0f32);
        for q in &waves {
            let s = ((q[0] * x + q[1] * y) * std::f32::consts::TAU + q[2]).sin() * q[3];
            l += s;
            u += s * q[4] * 0.25;
            v += s * q[5] * 0.25;
        }
        *p = [(l + v).clamp(0.05, 0.95), (l - 0.2 * u - 0.5 * v).clamp(0.05, 0.95), (l + u).clamp(0.05, 0.95), 1.0];
    }
    Image { w: w as u32, h: h as u32, px, color_space: "rec709".into() }
}
/// A timeline of one picture for `secs`.
fn of_picture(a: &App, d: &Path, i: &Image, secs: f64) {
    let f = d.join("picture.png");
    pn_media::save_image(&f, i, ImageFormat::Png16, 1.0).unwrap();
    call(a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [i.w, i.h]}));
    call(a, "color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
    let m = call(a, "media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    call(a, "media_set", json!({"op": "set", "ids": [m], "values": {"color_space": "rec709"}}));
    call(a, "place", json!({"source": {"media": m, "duration": secs.to_string()}, "mode": "append"}));
}
/// `out-h264`, `out-hevc`, `out-settings`: the bit rate of a file is the one that was asked for; three times as much is three times as much.
#[test]
#[ignore = "uses the hardware encoder"]
fn the_bit_rate_is_the_one_that_was_asked_for() {
    let d = dir("rate");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "noise", "duration": "8"}, "mode": "append"}));
    for codec in ["h264", "hevc", "hevc10"] {
        let of = |want: f64| {
            let f = d.join(format!("{codec}-{want}.mp4"));
            render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "bitrate_mbps": want, "audio": "none"}}));
            let got = mbps(&f, 8.0);
            println!("{codec}: {want} Mb/s asked for, {got:.2}");
            assert!((0.8..1.25).contains(&(got / want)), "{codec}: {got:.2} Mb/s instead of {want}");
            got
        };
        let (low, high) = (of(6.0), of(18.0));
        assert!((2.4..3.75).contains(&(high / low)), "{codec}: {low:.2} and {high:.2}");
    }
}
/// `out-h264`, `out-hevc`, `out-settings`: more quality is a larger file and a picture that is nearer to what was rendered, at every step.
#[test]
#[ignore = "uses the hardware encoder"]
fn more_quality_is_nearer_to_the_picture() {
    let d = dir("quality");
    let a = app();
    let i = scenery(1280, 720);
    of_picture(&a, &d, &i, 1.0);
    let want: Vec<f32> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    for codec in ["h264", "hevc", "hevc10"] {
        let mut last = (0u64, 0.0);
        for q in [0.2, 0.5, 0.8] {
            let f = d.join(format!("{codec}-{q}.mp4"));
            render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "quality": q, "audio": "none"}}));
            let now = (std::fs::metadata(&f).unwrap().len(), psnr(&frames(&f, "bt709", 1280, 720)[12], &want));
            println!("{codec} {q}: {} bytes, {:.2} dB", now.0, now.1);
            assert!(now.0 as f64 > last.0 as f64 * 1.15 && now.1 > last.1 + 0.5, "{codec} {q}: {now:?} after {last:?}");
            last = now;
        }
        assert!(last.1 > 38.0, "{codec}: {last:?}");
    }
}
/// `out-hevc`: of a ramp of 1,024 steps at least 900 are there in ten bits (in codes of the full range: the range of video has 877 between black and white,
/// of which at least 860 are there).
#[test]
#[ignore = "uses the hardware encoder"]
fn a_ramp_keeps_its_codes() {
    let d = dir("ramp");
    let a = app();
    let (w, h) = (2048usize, 1152usize);
    // two pixels a step, as whole lines of the picture; 16 bits
    let px = (0..w * h).map(|i| [((i % w) / 2) as f32 / 1023.0; 3]).map(|v| [v[0], v[1], v[2], 1.0]).collect();
    of_picture(&a, &d, &Image { w: w as u32, h: h as u32, px, color_space: "rec709".into() }, 1.0);
    for (codec, ext) in [("hevc10", "mp4"), ("hevc42210", "mov")] {
        for (full, least) in [(true, 900), (false, 860)] {
            let f = d.join(format!("{codec}-{full}.{ext}"));
            render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "quality": 1.0, "full_range": full, "audio": "none"}}));
            // the luma itself, ten bits, the middle of the twelfth frame
            let fmt = if codec == "hevc10" { "yuv420p10le" } else { "yuv422p10le" };
            let o = tool("ffmpeg", &["-v", "error", "-i", f.to_str().unwrap(), "-vf", "select=eq(n\\,12)", "-f", "rawvideo", "-pix_fmt", fmt, "-frames:v", "1", "-"]);
            let row: Vec<u16> = (0..w).map(|x| u16::from_le_bytes([o.stdout[((h / 2) * w + x) * 2], o.stdout[((h / 2) * w + x) * 2 + 1]])).collect();
            let codes: std::collections::BTreeSet<u16> = row.iter().copied().collect();
            println!("{codec} full {full}: {} codes of {} to {}", codes.len(), codes.first().unwrap(), codes.last().unwrap());
            assert!(codes.len() >= least, "{codec} full {full}: {} codes", codes.len());
        }
    }
}
/// `out-prores`: every flavour gives the picture back with 45 dB at least.
#[test]
#[ignore = "uses the hardware encoder"]
fn every_prores_is_within_45_db() {
    let d = dir("prores");
    let a = app();
    let i = scenery(1920, 1080);
    of_picture(&a, &d, &i, 0.4);
    let want: Vec<f32> = i.px.iter().flat_map(|p| [p[0], p[1], p[2]]).collect();
    let mut found = vec![];
    for codec in ["prores422_proxy", "prores422_lt", "prores422", "prores422_hq", "prores4444", "prores4444_xq"] {
        let f = d.join(format!("{codec}.mov"));
        render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "audio": "none"}}));
        let of = frames(&f, "bt709", 1920, 1080);
        assert_eq!(of.len(), 10, "{codec}");
        let v = psnr(&of[5], &want);
        println!("{codec}: {v:.2} dB");
        if v < 45.0 {
            found.push(format!("{codec}: {v:.2} dB"));
        }
    }
    assert!(found.is_empty(), "{found:?}");
}
/// `out-h264`: the profile of a file is the one that was chosen, with a key frame where it was asked for and eight bits of 4:2:0.
#[test]
#[ignore = "uses the hardware encoder"]
fn the_profile_is_the_one_that_was_chosen() {
    let d = dir("profile");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [1280, 720]}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "noise", "duration": "2"}, "mode": "append"}));
    for (profile, level, want) in [("baseline", "3.1", "Constrained Baseline"), ("main", "4.0", "Main"), ("high", "5.1", "High"), ("auto", "auto", "High")] {
        let f = d.join(format!("{profile}.mp4"));
        render(&a, json!({"op": "add", "path": f, "settings": {"codec": "h264", "profile": profile, "level": level, "bitrate_mbps": 8, "gop_secs": 0.4, "audio": "none"}}));
        let v = ffprobe(&f, "stream=profile,level,has_b_frames,pix_fmt");
        let v = &v["streams"][0];
        let got = v["profile"].as_str().unwrap_or("");
        assert!(got == want || profile == "baseline" && got == "Baseline", "{profile}: {v}");
        assert!(level == "auto" || v["level"].as_f64().map(|l| l / 10.0) == level.parse().ok(), "{profile}: {v}");
        assert_eq!(v["pix_fmt"], "yuv420p", "{profile}");
        let keys = ffprobe(&f, "packet=flags");
        let at: Vec<usize> = keys["packets"].as_array().unwrap().iter().enumerate().filter(|(_, p)| p["flags"].as_str().unwrap().starts_with('K')).map(|x| x.0).collect();
        assert!(at[0] == 0 && at.windows(2).all(|w| w[1] - w[0] <= 10) && 50 - at[at.len() - 1] <= 10, "{profile}: key frames every 0.4 s: {at:?}");
    }
}
/// `out-color-tags`: Rec.709 as 1-1-1 (what other programs call 709-A) and, by choice, as 1-2-1, in MOV and MP4: both programs read what was asked for.
#[test]
#[ignore = "uses the hardware encoder"]
fn the_transfer_of_709_is_a_choice() {
    let d = dir("tags");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [640, 360]}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "smpte_bars", "duration": "0.4"}, "mode": "append"}));
    for (codec, ext) in [("h264", "mp4"), ("h264", "mov"), ("hevc10", "mp4"), ("hevc10", "mov"), ("prores422", "mov")] {
        for (n, name) in [(0, Some("bt709")), (1, Some("bt709")), (2, None)] {
            let f = d.join(format!("{codec}-{n}.{ext}"));
            // (nothing asked for is 1-1-1)
            let values = if n == 0 { json!({}) } else { json!({"tag_transfer": n}) };
            render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "audio": "none"}, "values": values}));
            let t = pn_media::probe(&f).unwrap().video[0].tags.clone();
            assert_eq!((t.primaries, t.transfer, t.matrix), (1, if n == 2 { 2 } else { 1 }, 1), "{codec}.{ext} {n}");
            let v = ffprobe(&f, "stream=color_primaries,color_transfer,color_space");
            let v = &v["streams"][0];
            assert_eq!((v["color_primaries"].as_str(), v["color_space"].as_str()), (Some("bt709"), Some("bt709")), "{codec}.{ext} {n}: {v}");
            assert_eq!(v["color_transfer"].as_str().filter(|x| *x != "unknown"), name, "{codec}.{ext} {n}: {v}");
        }
    }
}
/// `cm-data-levels`: ramps of 16 to 235 and of 0 to 255 go into a file and come back, each step as the code of eight bits that it was, whether the levels of
/// the file are said by itself or by hand (steps of seven pixels: what a codec does to one pixel is its own).
#[test]
#[ignore = "uses the hardware encoder"]
fn ramps_come_back_from_a_file() {
    dir("levels");
    let (w, h) = (1792usize, 256usize);
    // 256 steps: the codes of the full range
    let px = (0..w * h).map(|i| [((i % w) / 7) as f32 / 255.0; 3]).map(|v| [v[0], v[1], v[2], 1.0]).collect();
    let i = Image { w: w as u32, h: h as u32, px, color_space: "rec709".into() };
    let steps = |p: &[[f32; 4]]| -> Vec<f32> {
        (0..256).map(|k| (100..156).flat_map(|y| (2..5).map(move |x| p[y * w + k * 7 + x][1])).sum::<f32>() / (56.0 * 3.0)).collect()
    };
    for (codec, ext, range, quality) in [("prores4444", "mov", "video", 1.0), ("prores422_hq", "mov", "video", 1.0), ("hevc10", "mp4", "video", 1.0), ("hevc10", "mp4", "full", 1.0), ("hevc10", "mov", "full", 1.0)] {
        let a = app();
        let d = dir(&format!("levels/{codec}-{ext}-{range}"));
        of_picture(&a, &d, &i, 0.4);
        let f = d.join(format!("made.{ext}"));
        render(&a, json!({"op": "add", "path": f, "settings": {"codec": codec, "quality": quality, "full_range": range == "full", "audio": "none"}}));
        // another program sees the levels that were meant: black and white of ten bits
        let fmt = if codec == "hevc10" { "yuv420p10le" } else { "yuv444p10le" };
        let o = tool("ffmpeg", &["-v", "error", "-i", f.to_str().unwrap(), "-f", "rawvideo", "-pix_fmt", fmt, "-frames:v", "1", "-"]);
        let luma = |x: usize| u16::from_le_bytes([o.stdout[(128 * w + x) * 2], o.stdout[(128 * w + x) * 2 + 1]]) as i32;
        let (black, white) = if range == "full" { (0, 1023) } else { (64, 940) };
        assert!((luma(3) - black).abs() <= 1 && (luma(w - 4) - white).abs() <= 1, "{codec} {range}: {} to {}", luma(3), luma(w - 4));
        // back again: what the file says, and by hand
        for said in ["auto", range] {
            let b = app();
            call(&b, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [w, h]}));
            call(&b, "color_manage", json!({"op": "set", "values": {"output": "rec709"}}));
            let m = call(&b, "media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
            if said != "auto" {
                call(&b, "media_set", json!({"op": "set", "ids": [m], "values": {"range": said}}));
            }
            call(&b, "place", json!({"source": {"media": m}, "mode": "append"}));
            let out = d.join(format!("{said}.png"));
            render(&b, json!({"op": "add", "path": out, "from": "5f", "to": "6f", "settings": {"kind": "still", "image_format": "png16"}}));
            let got = steps(&pn_media::load_image(&out).unwrap().px);
            let off: Vec<String> = got.iter().enumerate().filter(|(k, v)| (*v * 255.0).round() as usize != *k).map(|(k, v)| format!("{k}: {:.2}", v * 255.0)).collect();
            println!("{codec}.{ext} {range} said {said}: {} of 256 steps are another code", off.len());
            assert!(off.is_empty(), "{codec}.{ext} {range} said {said}: {off:?}");
        }
    }
}
/// `media-proxy`: a proxy has the codec and the height that were chosen, and is larger than its media in no case.
#[test]
#[ignore = "uses the hardware encoder"]
fn a_proxy_has_the_codec_and_the_height_that_were_chosen() {
    let d = dir("proxy");
    let clip = d.join("clip.mov");
    tool("ffmpeg", &["-y", "-v", "error", "-f", "lavfi", "-i", "testsrc2=s=1280x720:r=25:d=0.96", "-c:v", "prores_ks", "-profile:v", "3", "-pix_fmt", "yuv422p10le", "-color_primaries", "bt709", "-color_trc", "bt709", "-colorspace", "bt709", "-threads", "4", clip.to_str().unwrap()]);
    for (codec, name, want, high) in [("prores422_proxy", "prores", 360, 360), ("hevc10", "hevc", 540, 540), ("hevc10", "hevc", 2160, 720), ("prores422_proxy", "prores", 180, 180)] {
        let a = app();
        a.engine.background.pretend(Some((0, false, false)));
        let m = call(&a, "media_import", json!({"paths": [clip]}))["imported"][0]["id"].as_str().unwrap().to_string();
        let r = call(&a, "media_proxy", json!({"op": "generate", "ids": [m], "codec": codec, "height": want}));
        let end = Instant::now() + Duration::from_secs(120);
        loop {
            let j = call(&a, "job", json!({"op": "wait", "job": r["jobs"][0]["job"], "timeout": 25}));
            if !matches!(j["state"].as_str(), Some("queued" | "running")) {
                assert_eq!(j["state"], "done", "{j}");
                break;
            }
            assert!(Instant::now() < end);
        }
        let s = call(&a, "media_proxy", json!({"op": "status"}));
        assert_eq!(s["items"][0]["state"], "ready", "{s}");
        let file = PathBuf::from(a.project().media.values().next().unwrap().proxy_path.clone());
        let v = ffprobe(&file, "stream=codec_name,width,height,codec_tag_string,nb_frames");
        let v = &v["streams"][0];
        assert_eq!((v["codec_name"].as_str(), v["height"].as_u64(), v["width"].as_u64(), v["nb_frames"].as_str()), (Some(name), Some(high), Some(high * 16 / 9), Some("24")), "{codec} {want}: {v}");
        assert!(codec != "prores422_proxy" || v["codec_tag_string"] == "apco", "{v}");
        a.engine.shutdown(false);
        let _ = std::fs::remove_file(&file);
    }
}
/// `mcp-jobs`: an encode that is cancelled has ended, and left nothing, within a second (4K, in the middle of it; says the time).
#[test]
#[ignore = "uses the hardware encoder"]
fn an_encode_is_cancelled_within_a_second() {
    let d = dir("cancel");
    let a = app();
    call(&a, "timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [3840, 2160]}));
    call(&a, "place", json!({"source": {"kind": "generator", "generator": "noise", "duration": "60"}, "mode": "append"}));
    let f = d.join("long.mp4");
    let j = call(&a, "render", json!({"op": "add", "path": f, "settings": {"codec": "hevc10", "bitrate_mbps": 60, "audio": "none"}}));
    let end = Instant::now() + Duration::from_secs(60);
    loop {
        let s = call(&a, "job", json!({"op": "get", "job": j["job"]}));
        if s["frames_done"].as_u64().unwrap_or(0) >= 30 {
            break;
        }
        assert!(Instant::now() < end && matches!(s["state"].as_str(), Some("queued" | "running")), "{s}");
        std::thread::sleep(Duration::from_millis(10));
    }
    let t = Instant::now();
    call(&a, "render", json!({"op": "cancel", "job": j["job"]}));
    let s = call(&a, "job", json!({"op": "wait", "job": j["job"], "timeout": 20}));
    let took = t.elapsed();
    println!("cancelled in {:.0} ms", took.as_secs_f64() * 1000.0);
    assert_eq!(s["state"], "cancelled", "{s}");
    assert!(took < Duration::from_secs(1), "{took:?}");
    assert!(std::fs::read_dir(&d).unwrap().next().is_none(), "something is left behind");
}
