//! out-gif: GIF, APNG and WebP through `render`: size, frame rate, loop and transparency of the file are those of the settings, read from its bytes by this
//! test alone; the size that is told before is the size that it has; GIF has a palette of its picture's colours and is dithered. Nothing of it needs an
//! encoder of the hardware (the encoder lock is closed for this run).
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::Arc;

struct Kit {
    app: Arc<App>,
    d: PathBuf,
}
impl Drop for Kit {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.d);
    }
}
/// A picture as a camera makes one: soft shapes, texture, a little noise.
fn photo(w: usize, h: usize) -> pn_media::Image {
    let mut x = 0x2545_f491_4f6c_dd1du64;
    let mut noise = || {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        (x % 1000) as f32 / 1000.0 - 0.5
    };
    let px = (0..w * h).map(|i| {
        let (u, v) = ((i % w) as f32 / w as f32, (i / w) as f32 / h as f32);
        let t = 0.12 * ((u * 40.0).sin() * (v * 31.0).cos());
        let n = 0.03 * noise();
        [(0.3 + 0.4 * u + t + n).clamp(0.0, 1.0), (0.2 + 0.5 * v - t + n).clamp(0.0, 1.0), (0.6 - 0.4 * u * v + n).clamp(0.0, 1.0), 1.0]
    });
    pn_media::Image { w: w as u32, h: h as u32, px: px.collect(), color_space: "srgb".into() }
}
impl Kit {
    /// `what`: noise (every pixel is new in every picture), pan (a photograph that moves), still (a title on a plain ground).
    fn new(name: &str, what: &str) -> Kit {
        let d = std::env::temp_dir().join(format!("pn-anim-out-{name}-{what}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        let e = Engine::with(Document::new(Project::default()));
        e.sound.set_silent();
        let k = Kit { app: App::new(e), d };
        k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [320, 180]}));
        k.ok("color_manage", json!({"op": "set", "values": {"output": "srgb"}}));
        match what {
            "noise" => _ = k.ok("place", json!({"source": {"kind": "generator", "generator": "noise", "duration": "2"}, "mode": "append"})),
            "pan" => {
                let f = k.d.join("photo.png");
                pn_media::save_image(&f, &photo(640, 360), pn_media::ImageFormat::Png8, 1.0).unwrap();
                let m = k.ok("media_import", json!({"paths": [f]}));
                let o = k.ok("place", json!({"source": {"media": m["imported"][0]["id"], "duration": "2"}, "mode": "append"}));
                for (at, x) in [(0.0, -0.2), (1.96, 0.2)] {
                    k.ok("keyframe", json!({"op": "add", "target": o["video"][0], "param": "position", "at": at, "value": [x, 0.0]}));
                }
            }
            "clear" => _ = k.ok("title", json!({"op": "add", "text": "Pounce", "dur": "2", "track": "V1"})),
            _ => {
                k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "2"}, "mode": "append"}));
                k.ok("title", json!({"op": "add", "text": "Pounce", "dur": "2"}));
            }
        }
        k
    }
    fn call(&self, tool: &str, v: Value) -> std::result::Result<Value, String> {
        self.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).map(|o| o.json).map_err(|e| format!("{e:#}"))
    }
    #[track_caller]
    fn ok(&self, tool: &str, v: Value) -> Value {
        self.call(tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e}"))
    }
    /// Renders, and says what was told before it.
    #[track_caller]
    fn render(&self, file: &str, settings: Value) -> (PathBuf, Value, Value) {
        let p = self.d.join(file);
        let o = self.ok("render", json!({"op": "add", "path": p, "start": false, "settings": settings}));
        let told = self.ok("job", json!({"op": "get", "job": o["job"]}));
        let deep = self.ok("render", json!({"op": "check", "job": o["job"], "deep": true}));
        self.ok("render", json!({"op": "start", "job": o["job"]}));
        let w = self.ok("job", json!({"op": "wait", "job": o["job"], "timeout": 60}));
        assert_eq!(w["state"], "done", "{file}: {w}");
        (p, told, deep)
    }
}
/// What a file says of itself.
#[derive(Debug, Default, PartialEq)]
struct Says {
    size: (u32, u32),
    /// How often it plays, 0 for ever.
    plays: u32,
    /// How long every picture stands, in thousandths of a second (GIF and WebP) or as a fraction (APNG).
    delays: Vec<(u32, u32)>,
    alpha: bool,
}
fn gif(d: &[u8]) -> Says {
    let n = |i: usize| u16::from_le_bytes([d[i], d[i + 1]]) as u32;
    assert_eq!(&d[..6], b"GIF89a");
    let mut s = Says { size: (n(6), n(8)), plays: 1, ..Default::default() };
    let mut i = 13 + if d[10] & 0x80 != 0 { 3 << ((d[10] & 7) + 1) } else { 0 };
    let blocks = |mut i: usize| {
        while d[i] != 0 {
            i += d[i] as usize + 1
        }
        i + 1
    };
    let mut wait = 0;
    loop {
        match d[i] {
            0x21 if d[i + 1] == 0xff => {
                assert_eq!(&d[i + 3..i + 14], b"NETSCAPE2.0");
                // it says how often it starts again
                s.plays = if n(i + 16) == 0 { 0 } else { n(i + 16) + 1 };
                i = blocks(i + 14)
            }
            0x21 if d[i + 1] == 0xf9 => {
                wait = n(i + 4);
                s.alpha |= d[i + 3] & 1 == 1 && d[i + 3] >> 2 & 7 == 2;
                i = blocks(i + 2)
            }
            0x21 => i = blocks(i + 2),
            0x2c => {
                assert!(n(i + 1) + n(i + 5) <= s.size.0 && n(i + 3) + n(i + 7) <= s.size.1);
                s.delays.push((wait * 10, 1000));
                i = blocks(i + 10 + if d[i + 9] & 0x80 != 0 { 3 << ((d[i + 9] & 7) + 1) } else { 0 } + 1)
            }
            0x3b => {
                assert_eq!(i + 1, d.len(), "nothing behind the end");
                return s;
            }
            x => panic!("block {x:#x} at {i}"),
        }
    }
}
fn apng(d: &[u8]) -> Says {
    assert_eq!(&d[..8], b"\x89PNG\r\n\x1a\n");
    let n = |i: usize| u32::from_be_bytes(d[i..i + 4].try_into().unwrap());
    let m = |i: usize| u16::from_be_bytes([d[i], d[i + 1]]) as u32;
    let (mut s, mut i, mut frames) = (Says::default(), 8, 0);
    while i < d.len() {
        let (len, at) = (n(i) as usize, i + 8);
        match &d[i + 4..i + 8] {
            b"IHDR" => (s.size, s.alpha) = ((n(at), n(at + 4)), d[at + 9] == 6),
            b"acTL" => (frames, s.plays) = (n(at), n(at + 4)),
            b"fcTL" => s.delays.push((m(at + 20), m(at + 22))),
            _ => {}
        }
        i = at + len + 4;
    }
    assert_eq!(frames as usize, s.delays.len());
    s
}
fn webp(d: &[u8]) -> Says {
    assert!(&d[..4] == b"RIFF" && &d[8..12] == b"WEBP" && u32::from_le_bytes(d[4..8].try_into().unwrap()) as usize == d.len() - 8);
    let n24 = |i: usize| u32::from_le_bytes([d[i], d[i + 1], d[i + 2], 0]);
    let (mut s, mut i) = (Says::default(), 12);
    while i < d.len() {
        let (len, at) = (u32::from_le_bytes(d[i + 4..i + 8].try_into().unwrap()) as usize, i + 8);
        match &d[i..i + 4] {
            b"VP8X" => (s.size, s.alpha) = ((n24(at + 4) + 1, n24(at + 7) + 1), d[at] & 0x10 != 0),
            b"ANIM" => s.plays = u16::from_le_bytes([d[at + 4], d[at + 5]]) as u32,
            b"ANMF" => s.delays.push((n24(at + 12), 1000)),
            _ => {}
        }
        i = at + len + (len & 1);
    }
    s
}
fn says(p: &Path) -> Says {
    let d = std::fs::read(p).unwrap();
    match p.extension().unwrap().to_str().unwrap() {
        "gif" => gif(&d),
        "webp" => webp(&d),
        _ => apng(&d),
    }
}
#[test]
fn count_delays_loop_size_and_transparency_are_those_of_the_settings() {
    let k = Kit::new("matrix", "clear");
    // rate, as a fraction, pictures of two seconds; how often; transparency; size
    let table: [(&str, (u32, u32), usize, u32, bool, (u32, u32)); 5] =
        [("10", (10, 1), 20, 0, true, (160, 90)), ("15", (15, 1), 30, 1, false, (96, 54)), ("23.976", (24000, 1001), 48, 3, true, (64, 64)), ("25", (25, 1), 50, 2, false, (320, 180)), ("12", (12, 1), 24, 1000, true, (40, 90))];
    for (format, ext) in [("gif", "gif"), ("apng", "png"), ("webp", "webp")] {
        for (i, (rate, (num, den), count, plays, alpha, size)) in table.into_iter().enumerate() {
            let set = json!({"codec": format, "rate": rate, "loops": plays, "alpha": if alpha { "straight" } else { "none" }, "width": size.0, "height": size.1});
            let (p, told, _) = k.render(&format!("{i}.{ext}"), set);
            let s = says(&p);
            let who = format!("{format} {i}");
            assert_eq!((s.size, s.delays.len(), s.plays), (size, count, plays), "{who}");
            // transparent is what was asked for; (a WebP without it may still leave out what has not changed)
            assert!(s.alpha == alpha || format == "webp" && !alpha, "{who}: {}", s.alpha);
            assert_eq!((told["delivery"]["codec"].as_str(), told["delivery"]["size"].clone()), (Some(format), json!([size.0, size.1])), "{who}: {told}");
            assert_eq!(told["frames"], 50, "{who}");
            // every picture stands as long as the rate says, as finely as the format can: errors do not add up
            let unit = match format {
                "gif" => 10.0,
                _ => 1.0,
            };
            let mut at = 0.0;
            for (n, d) in s.delays.iter().enumerate() {
                if format == "apng" {
                    assert_eq!(d.0 as u64 * num as u64, d.1 as u64 * den as u64, "{who} picture {n}: {d:?}");
                }
                at += d.0 as f64 * 1000.0 / d.1 as f64;
                let exact = (n + 1) as f64 * 1000.0 * den as f64 / num as f64;
                assert!((at - exact).abs() <= unit / 2.0 + 1e-6, "{who} picture {n}: {at} ms, not {exact}");
            }
        }
    }
    // a codec that is none of a movie is an animation, and nothing else
    let (p, _, _) = k.render("say.gif", json!({"kind": "animation", "animation": "gif", "codec": "gif", "rate": "5"}));
    assert_eq!(says(&p).delays.len(), 10);
    for bad in [json!({"codec": "gif", "kind": "movie"}), json!({"codec": "webp", "animation": "gif"})] {
        let e = k.call("render", json!({"op": "add", "path": k.d.join("no.gif"), "settings": bad})).unwrap_err();
        assert!(e.contains("is an animation"), "{e}");
    }
}
/// The size that a deep check tells is the size of the file, whatever the pictures are; without one it is that of ordinary moving pictures.
#[test]
fn size_is_within_the_estimate() {
    for what in ["noise", "pan", "still"] {
        let k = Kit::new("size", what);
        for (format, ext) in [("gif", "gif"), ("apng", "png"), ("webp", "webp")] {
            let (p, told, deep) = k.render(&format!("a.{ext}"), json!({"codec": format, "rate": "12.5", "width": 240, "height": 136}));
            let is = std::fs::metadata(&p).unwrap().len() as f64;
            let f = deep["findings"].as_array().unwrap().iter().find(|f| f["kind"] == "size").unwrap_or_else(|| panic!("{deep}"));
            let (said, rough) = (f["value"].as_f64().unwrap(), told["estimated_bytes"].as_f64().unwrap());
            println!("{what} {format}: {is} bytes, {said} measured ({:.2}), {rough} roughly ({:.2})", is / said, is / rough);
            assert!((is - said).abs() <= said * 0.25 + 1500.0, "{what} {format}: {is} bytes, not {said}");
            assert!(f["message"].as_str().unwrap().contains("places") && f["level"] == "info", "{f}");
            if what == "pan" {
                assert!(is < rough * 1.5 && is > rough / 4.0, "{format}: {is} bytes, {rough} were said of ordinary pictures");
            }
        }
        // no size is measured of what is none, and none where the hardware would code it
        for set in [json!({"kind": "still", "image_format": "png8"}), json!({"codec": "heics"})] {
            let o = k.ok("render", json!({"op": "add", "start": false, "path": k.d.join(if set["kind"] == "still" { "s.png" } else { "s.heics" }), "settings": set}));
            let deep = k.ok("render", json!({"op": "check", "job": o["job"], "deep": true}));
            assert!(deep["findings"].as_array().unwrap().iter().all(|f| f["kind"] != "size"), "{deep}");
        }
    }
}
/// What GIF does with many colours: the palette is of the colours that are there, and dithering keeps the light of every place.
#[test]
fn gif_has_its_own_palette_and_is_dithered() {
    let k = Kit::new("palette", "pan");
    let (truth, _, _) = k.render("t.png", json!({"kind": "still", "image_format": "png8", "width": 240, "height": 136}));
    let truth = pn_media::load_image(&truth).unwrap();
    let local = |i: &pn_media::Image| -> f32 {
        // the mean of places of 8 x 8, against that of the picture
        let (w, h) = (i.w as usize, i.h as usize);
        let mean = |i: &pn_media::Image, x: usize, y: usize, c: usize| (0..64).map(|k| i.px[(y * 8 + k / 8) * w + x * 8 + k % 8][c]).sum::<f32>() / 64.0;
        let places: Vec<(usize, usize)> = (0..h / 8).flat_map(|y| (0..w / 8).map(move |x| (x, y))).collect();
        places.iter().map(|(x, y)| (0..3).map(|c| (mean(i, *x, *y, c) - mean(&truth, *x, *y, c)).abs()).sum::<f32>()).sum::<f32>() / places.len() as f32
    };
    let mse = |i: &pn_media::Image| i.px.iter().zip(&truth.px).map(|(a, b)| (0..3).map(|c| (a[c] - b[c]).powi(2)).sum::<f32>()).sum::<f32>() / i.px.len() as f32;
    let mut got = vec![];
    for (dither, colors) in [("none", 64), ("diffusion", 64), ("ordered", 64), ("none", 256), ("none", 8)] {
        let (p, _, _) = k.render(&format!("{dither}{colors}.gif"), json!({"codec": "gif", "rate": "5", "dither": dither, "colors": colors, "width": 240, "height": 136}));
        let i = pn_media::load_image(&p).unwrap();
        let used = i.px.iter().map(|p| p.map(|v| (v * 255.0).round() as u8)).collect::<std::collections::BTreeSet<_>>().len();
        assert!(used <= colors && used > colors / 2, "{dither} {colors}: {used} colours");
        got.push((mse(&i), local(&i)));
    }
    println!("{got:?}");
    // a palette for every picture alike, as even as it can be (4 x 4 x 4)
    let even = truth.px.iter().map(|p| (0..3).map(|c| ((p[c] * 3.0).round() / 3.0 - p[c]).powi(2)).sum::<f32>()).sum::<f32>() / truth.px.len() as f32;
    assert!(got[0].0 < even * 0.25, "its own palette: {} against {even}", got[0].0);
    assert!(got[3].0 < got[0].0 * 0.6 && got[0].0 < got[4].0 * 0.4, "more colours, less error: {got:?}");
    assert!(got[1].1 < got[0].1 * 0.8 && got[2].1 < got[0].1, "places keep their light: {got:?}");
}
