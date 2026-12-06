//! vr-spatial: recordings of both eyes: imported, edited together, converged, looked at by eye, written again with what they say.
//! tests/recorded/spatial.mov is written by `writes_both_eyes` (POUNCE_KEEP names the file): MV-HEVC of the system's encoder.
mod cutting;
mod recorded;
use cutting::*;
use pn_media::{AudioCodec, OpenOptions, VideoCodec, WriterSettings};
use pn_model::around::Stereo;
use pn_base::FrameRate;
use pn_model::decode::Decode;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const W: usize = 640;
const H: usize = 360;
const N: i64 = 12;
const EYES: Stereo = Stereo { baseline: 19_240, field_of_view: 63_400, disparity: 250, hero: 1 };
/// Where the square of an eye begins: the right eye sees it further to the left.
fn at(eye: u8, n: i64) -> usize {
    300 + 4 * n as usize - if eye == 2 { 24 } else { 0 }
}
/// Brightness of an eye.
fn luma(eye: u8, n: i64, x: usize, y: usize) -> f32 {
    let a = at(eye, n);
    if (a..a + 48).contains(&x) && (150..210).contains(&y) { 0.9 } else { 0.2 + 0.2 * x as f32 / W as f32 + if eye == 2 { 0.1 * y as f32 / H as f32 } else { 0.0 } }
}
fn fill(pb: &mut pn_gpu::NewPixelBuffer, eye: u8, n: i64) {
    pb.map_write(0, |d, bpr| {
        for y in 0..H {
            for x in 0..W {
                d[y * bpr + x] = (16.0 + 219.0 * luma(eye, n, x, y)).round() as u8
            }
        }
    })
    .unwrap();
    pb.map_write(1, |d, _| d.fill(128)).unwrap();
}
fn write(p: &Path) {
    let s = WriterSettings { replace: true, codec: VideoCodec::Hevc, width: W as u32, height: H as u32, rate: FrameRate::new(24, 1), bitrate: 400_000, audio: AudioCodec::None, eyes: Some(EYES), ..Default::default() };
    let mut w = pn_media::create_writer(p, &s).unwrap_or_else(|e| panic!("{e:#}"));
    for n in 0..N {
        let (mut l, mut r) = (w.pixel_buffer().unwrap(), w.pixel_buffer().unwrap());
        fill(&mut l, 1, n);
        fill(&mut r, 2, n);
        w.append_eyes(n, l.freeze(), r.freeze()).unwrap_or_else(|e| panic!("{e:#}"));
    }
    w.finish().unwrap_or_else(|e| panic!("{e:#}"));
}
fn fixture() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/recorded/spatial.mov")
}
/// The brightness of an eye of a file (0: what a flat picture shows), as it is decoded.
fn decoded(p: &Path, eye: u8, n: i64) -> Vec<f32> {
    let v = pn_media::open_video(p, 0, OpenOptions { decode: Decode { eye, ..Default::default() }, ..Default::default() }).unwrap_or_else(|e| panic!("{e:#}"));
    let f = v.get(n).unwrap_or_else(|e| panic!("eye {eye} of {n}: {e:#}"));
    assert_eq!(f.index, n);
    let full = f.color.full_range;
    let ten = pn_gpu::fourcc_str(f.pb.format()).starts_with('x');
    f.pb.map_read(0, |d, bpr| {
        (0..W * H).map(|i| {
            let v = if ten { u16::from_le_bytes([d[(i / W) * bpr + i % W * 2], d[(i / W) * bpr + i % W * 2 + 1]]) as f32 / 256.0 } else { d[(i / W) * bpr + i % W] as f32 };
            if full { v / 255.0 } else { (v - 16.0) / 219.0 }
        }).collect()
    })
    .unwrap()
}
fn apart(a: &[f32], b: impl Fn(usize, usize) -> f32) -> f32 {
    a.iter().enumerate().map(|(i, v)| (v - b(i % W, i / W)).abs()).sum::<f32>() / a.len() as f32
}
/// Where the square is in a picture: the first column that is bright in the middle row.
fn square(p: &[[f32; 4]], w: usize) -> i64 {
    let h = p.len() / w;
    (0..w).find(|x| p[(h / 2) * w + x][1] > 0.7).unwrap_or(0) as i64
}
fn film(name: &str, p: &Path, stereo: bool) -> Film {
    let mut f = picture_film(name, 1, (16, 16), (16, 16), |_, _, _| [0.0; 3]);
    f.call("timeline", json!({"op": "create", "name": "m", "rate": "24", "size": [W, H], "values": {"stereo": stereo}}));
    f.media = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    f.clip = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    f
}
fn eye(f: &Film, eye: u8, frame: i64) -> Vec<[f32; 4]> {
    let p = f.app.project();
    let s = p.active().unwrap().clone();
    pn_gpu::autorelease(|| f.app.engine.render_frame(&s, s.rate.from_frame(frame), &pn_render::RenderOpts { eye, ..pn_render::RenderOpts::new(s.width, s.height) }).unwrap().px)
}
/// Both layers, and what the file says of them.
fn says(p: &Path) {
    let i = pn_media::probe(p).unwrap();
    let v = &i.video[0];
    assert!(v.spatial && v.codec == "hevc", "{v:?}");
    let s = v.stereo.unwrap();
    assert_eq!((s.baseline, s.field_of_view, s.disparity, s.hero), (EYES.baseline, EYES.field_of_view, EYES.disparity, EYES.hero));
    let d = std::fs::read(p).unwrap();
    let has = |k: &[u8]| d.windows(k.len()).any(|w| w == k);
    assert!(has(b"hvcC") && has(b"lhvC") && has(b"vexu") && has(b"hfov") && has(b"stri") && has(b"cams"), "boxes");
    // the configuration of the second layer (ISO/IEC 14496-15 9.6.2: L-HEVC decoder configuration): a parameter set of layer 1 is in it
    let k = d.windows(4).position(|w| w == b"lhvC").unwrap();
    let n = u32::from_be_bytes(d[k - 4..k].try_into().unwrap()) as usize;
    assert!(n > 20, "lhvC of {n} bytes");
}
/// "exported MV-HEVC has two layers, baseline and field-of-view metadata" (the writer by itself, and an export of a timeline).
#[test]
#[ignore = "the hardware encoder: tools/qa/encoder.py"]
fn writes_both_eyes() {
    let d = std::env::temp_dir().join(format!("pn-spatial-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join("eyes.mov");
    write(&p);
    says(&p);
    for n in [0, 5, N - 1] {
        for e in [1u8, 2] {
            let x = apart(&decoded(&p, e, n), |x, y| luma(e, n, x, y));
            println!("eye {e} of {n}: {x:.4}");
            assert!(x < 0.01, "eye {e} of {n}: {x}");
        }
        // what a player of flat pictures shows is the left one
        assert!(apart(&decoded(&p, 0, n), |x, y| luma(1, n, x, y)) < 0.01);
    }
    if let Some(to) = std::env::var_os("POUNCE_KEEP") {
        std::fs::copy(&p, to).unwrap();
    }
    // a timeline of both eyes: everything on it is done to both, and the file has both again
    let f = film("spatial-out", &p, true);
    f.call("immersive", json!({"op": "stereo", "clips": [f.clip], "convergence": 2}));
    f.call("param_set", json!({"target": f.clip, "values": {"opacity": 80}}));
    let want: Vec<Vec<[f32; 4]>> = [1u8, 2].iter().map(|e| eye(&f, *e, 4)).collect();
    let out = f.dir.join("out.mov");
    let o = f.call("render", json!({"op": "add", "path": out, "settings": {"codec": "hevc", "audio": "none", "bitrate_mbps": 12}, "start": true}));
    let job = o["job"].as_str().unwrap_or_else(|| panic!("{o}")).to_string();
    let mut last = Value::Null;
    for _ in 0..40 {
        last = f.call("job", json!({"op": "wait", "job": job, "timeout": 20}));
        if matches!(last["state"].as_str(), Some("done" | "failed")) {
            break;
        }
    }
    assert_eq!(last["state"], "done", "{last}");
    says(&out);
    for (k, e) in [1u8, 2].iter().enumerate() {
        let got = decoded(&out, *e, 4);
        // (code values of the output: the raw picture of the renderer has the same)
        let x = got.iter().zip(&want[k]).map(|(a, b)| (a - b[1]).abs()).sum::<f32>() / got.len() as f32;
        println!("exported eye {e}: {x:.4}");
        assert!(x < 0.02, "exported eye {e}: {x}");
    }
    // a codec of one picture says that it is one
    let one = f.dir.join("one.mov");
    let o = f.call("render", json!({"op": "add", "path": one, "settings": {"codec": "h264", "audio": "none"}, "start": true}));
    let job = o["job"].as_str().unwrap().to_string();
    for _ in 0..40 {
        last = f.call("job", json!({"op": "wait", "job": job, "timeout": 20}));
        if matches!(last["state"].as_str(), Some("done" | "failed")) {
            break;
        }
    }
    assert!(last["state"] == "done" && last.to_string().contains("one picture a frame"), "{last}");
    assert!(!pn_media::probe(&one).unwrap().video[0].spatial);
    std::fs::remove_dir_all(&d).unwrap();
}
/// Import: both eyes are there, and what a flat picture shows; the file's numbers.
#[test]
fn both_eyes_are_read() {
    let p = fixture();
    says(&p);
    for n in [0, 3, 11] {
        for (e, as_) in [(1u8, 1u8), (2, 2), (0, 1)] {
            let x = apart(&decoded(&p, e, n), |x, y| luma(as_, n, x, y));
            assert!(x < 0.012, "eye {e} of {n}: {x}");
        }
    }
    let f = film("spatial-in", &p, true);
    let o = f.call("immersive", json!({"op": "get", "clips": [f.clip]}));
    let c = &o["clips"][0];
    assert!(o["stereo"] == true && c["baseline_mm"] == 19.24 && c["field_of_view"] == 63.4 && c["hero"] == "left", "{o}");
}
/// Both eyes are edited together: cut, trimmed, retimed, graded, with a title over both; each is seen by itself.
#[test]
fn both_eyes_are_edited_together() {
    let f = film("spatial-edit", &fixture(), true);
    let places = |k: i64| (square(&eye(&f, 1, k), W), square(&eye(&f, 2, k), W));
    assert!((places(0).0 - at(1, 0) as i64).abs() <= 2 && (places(0).1 - at(2, 0) as i64).abs() <= 2, "{:?}", places(0));
    // the one that a flat picture shows
    assert!((square(&f.picture(0), W) - at(1, 0) as i64).abs() <= 2);
    f.call("trim", json!({"op": "ripple", "clip": f.clip, "edge": "head", "delta": "3f"}));
    assert!((places(2).0 - at(1, 5) as i64).abs() <= 2 && (places(2).1 - at(2, 5) as i64).abs() <= 2, "{:?}", places(2));
    f.call("speed", json!({"op": "set", "clips": [f.clip], "speed": 0.5}));
    assert!((places(8).0 - at(1, 7) as i64).abs() <= 2 && (places(8).1 - at(2, 7) as i64).abs() <= 2, "{:?}", places(8));
    // a title lies over both, where it was put
    let bare = [eye(&f, 1, 0), eye(&f, 2, 0)];
    let t = f.call("title", json!({"op": "add", "text": "BOTH", "at": "0f", "dur": "10f", "values": {"size": 200, "shadow": false, "position": [0.5, 0.2]}}))["clip"].clone();
    let ink = |k: usize| -> Vec<usize> { eye(&f, k as u8 + 1, 0).iter().zip(&bare[k]).enumerate().filter(|(_, (a, b))| (a[1] - b[1]).abs() > 0.2).map(|x| x.0).collect() };
    let (l, r) = (ink(0), ink(1));
    // (but for pixels at its edge, where what lies below counts)
    let other = l.iter().filter(|i| r.binary_search(i).is_err()).count() + r.iter().filter(|i| l.binary_search(i).is_err()).count();
    assert!(l.len() > 200 && other * 50 < l.len(), "{} {} {other}", l.len(), r.len());
    f.call("edit", json!({"op": "delete", "clips": [t]}));
    // a grade is of both
    let before = [eye(&f, 1, 0), eye(&f, 2, 0)];
    f.call("param_set", json!({"target": f.clip.replace("clip:", "node:") + "/1", "values": {"exposure": 1}}));
    for (k, b) in before.iter().enumerate() {
        let a = eye(&f, k as u8 + 1, 0);
        assert!(a[100 * W + 100][1] > b[100 * W + 100][1] + 0.05, "eye {}: {} {}", k + 1, a[100 * W + 100][1], b[100 * W + 100][1]);
    }
}
/// Convergence shifts both eyes against each other by so much of the width; swapped eyes are each other's; a move by keys; one step back.
#[test]
fn convergence_is_adjusted() {
    let f = film("spatial-conv", &fixture(), true);
    let n = f.app.engine.doc.position().0;
    let between = |k: i64| square(&eye(&f, 1, k), W) - square(&eye(&f, 2, k), W);
    let own = between(0);
    assert!((own - 24).abs() <= 2, "{own}");
    for c in [2.0, -1.5, 5.0] {
        f.call("immersive", json!({"op": "stereo", "clips": [f.clip], "convergence": c}));
        let b = between(0);
        println!("{c}: {own} -> {b}");
        assert!((b - own - (c / 100.0 * W as f64).round() as i64).abs() <= 2, "{c}: {b}");
    }
    f.call("immersive", json!({"op": "stereo", "clips": [f.clip], "convergence": 0, "swap": true}));
    assert!((between(0) + own).abs() <= 2, "swapped: {}", between(0));
    f.call("immersive", json!({"op": "stereo", "clips": [f.clip], "swap": false}));
    f.call("immersive", json!({"op": "stereo", "clips": [f.clip], "convergence": 0, "at": "0f"}));
    f.call("immersive", json!({"op": "stereo", "clips": [f.clip], "convergence": 5, "at": "8f"}));
    assert!((between(4) - own - 16).abs() <= 2 && (between(8) - own - 32).abs() <= 2, "{} {}", between(4), between(8));
    while f.app.engine.doc.position().0 > n {
        f.undo()
    }
    assert!((between(0) - own).abs() <= 1 && f.clip().video.is_empty());
}
/// The eyes beside each other, red and cyan, apart from each other; in the viewer of the app, by itself.
#[test]
fn an_eye_is_looked_at() {
    let f = film("spatial-view", &fixture(), true);
    let pic = |e: &str| {
        let o = f.app.call(&pn_commands::Ctx::none(), "immersive", json!({"op": "view", "eye": e, "width": W, "format": "png"})).unwrap();
        let p = f.dir.join(format!("{e}.png"));
        std::fs::write(&p, &o.images[0].bytes).unwrap();
        pn_media::load_image(&p).unwrap()
    };
    let (l, r, both, ana, diff) = (pic("left"), pic("right"), pic("side_by_side"), pic("anaglyph"), pic("difference"));
    let col = |i: &pn_media::Image, x: usize, y: usize, k: usize| i.px[y * i.w as usize + x][k];
    let first = |i: &pn_media::Image, x0: usize, k: usize| (x0..i.w as usize).find(|x| col(i, *x, i.h as usize / 2, k) > 0.7).unwrap() as i64;
    let s = l.w as f64 / W as f64;
    assert!((first(&l, 0, 1) - (at(1, 0) as f64 * s) as i64).abs() <= 3 && (first(&r, 0, 1) - (at(2, 0) as f64 * s) as i64).abs() <= 3);
    assert!(both.w >= l.w, "{} {}", both.w, l.w);
    let half = both.w as usize / 2;
    let k = half as f64 / W as f64;
    assert!((first(&both, 0, 1) - (at(1, 0) as f64 * k) as i64).abs() <= 3 && (first(&both, half, 1) - half as i64 - (at(2, 0) as f64 * k) as i64).abs() <= 3);
    // red is of the left, cyan of the right eye
    assert!((first(&ana, 0, 0) - first(&l, 0, 0)).abs() <= 2 && (first(&ana, 0, 1) - first(&r, 0, 1)).abs() <= 2);
    // equal where both are: the middle of both squares; not where one of them begins
    let y = diff.h as usize / 2;
    let x = |v: f64| (v * s) as usize;
    assert!((col(&diff, x(at(1, 0) as f64 + 10.0), y, 1) - col(&diff, 4, 4, 1)).abs() < 0.1 && (col(&diff, x(at(2, 0) as f64 + 10.0), y, 1) - col(&diff, 4, 4, 1)).abs() > 0.15);
    // the viewer of the app
    let v = || f.app.engine.playback.view().eye;
    f.call("immersive", json!({"op": "viewer", "eye": "right"}));
    assert_eq!(v(), 2);
    f.call("immersive", json!({"op": "viewer", "eye": "off"}));
    assert_eq!(v(), 0);
    // a timeline of one picture shows that of everybody, whoever asks
    f.call("timeline", json!({"op": "settings", "values": {"stereo": false}}));
    assert_eq!(square(&eye(&f, 2, 0), W), square(&eye(&f, 1, 0), W));
}
/// What cannot be is said.
#[test]
fn what_has_one_picture_is_said() {
    let f = film("spatial-no", &fixture(), false);
    assert!(f.no("immersive", json!({"op": "view", "eye": "left"})).contains("one picture"));
    assert!(f.no("immersive", json!({"op": "viewer", "eye": "left"})).contains("one picture"));
    let bare = f.dir.join("bare.mov");
    let frames: Vec<Vec<u8>> = (0..3).map(|_| recorded::grey((64, 32), |_, _| 0.5)).collect();
    recorded::Movie { size: (64, 32), ..Default::default() }.write(&bare, &frames);
    let m = f.call("media_import", json!({"paths": [bare]}))["imported"][0]["id"].clone();
    let c = f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    assert!(f.no("immersive", json!({"op": "stereo", "clips": [c], "convergence": 1})).contains("not one of each eye"));
    assert!(f.no("param_set", json!({"target": c, "values": {"convergence": 1}})).contains("both eyes"));
}
