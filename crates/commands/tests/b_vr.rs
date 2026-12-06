//! vr-360: everything around as a picture: looked at, reframed, turned, with flat pictures and titles in it, effects that go over the seam, files that say it.
mod cutting;
mod recorded;
use cutting::*;
use pn_color::Mat3;
use serde_json::{Value, json};

const W: usize = 1024;
const H: usize = 512;
type V3 = [f64; 3];
/// Direction of a place of a picture of everything around.
fn round(u: f64, v: f64) -> V3 {
    let (lon, lat) = ((u - 0.5) * std::f64::consts::TAU, (v - 0.5) * std::f64::consts::PI);
    [lon.sin() * lat.cos(), lat.sin(), lon.cos() * lat.cos()]
}
/// What stands in a direction: smooth, and different everywhere.
fn stands(d: V3) -> [f32; 3] {
    let f = |x: f64| (0.5 + 0.38 * x) as f32;
    [f(d[0]), f(d[1]), f(d[2])]
}
/// A camera that looks to the right, up, and is rolled so that its picture is turned clockwise: directions of it in the world.
fn looks(yaw: f64, pitch: f64, roll: f64) -> Mat3 {
    let (a, b, c) = (yaw.to_radians(), pitch.to_radians(), roll.to_radians());
    let m = |ax: V3, by: V3, cz: V3| Mat3([ax[0], by[0], cz[0], ax[1], by[1], cz[1], ax[2], by[2], cz[2]]);
    // columns: where right, down and ahead of the camera point to
    let ahead = [a.sin() * b.cos(), -b.sin(), a.cos() * b.cos()];
    let right = [a.cos(), 0.0, -a.sin()];
    let down = [ahead[1] * right[2] - ahead[2] * right[1], ahead[2] * right[0] - ahead[0] * right[2], ahead[0] * right[1] - ahead[1] * right[0]];
    // the picture turned clockwise: what was to the right is below
    let turn = |x: f64, y: f64| -> V3 { std::array::from_fn(|k| right[k] * x + down[k] * y) };
    m(turn(c.cos(), -c.sin()), turn(c.sin(), c.cos()), ahead)
}
fn apply(m: &Mat3, d: V3) -> V3 {
    m.apply(d)
}
/// A recording of everything around (a still), on a timeline.
fn film(name: &str, size: (u32, u32), sphere: bool) -> Film {
    let mut f = picture_film(name, 1, (W, H), (64, 64), |_, x, y| stands(round(x as f64 / W as f64, y as f64 / H as f64)));
    f.call("media_set", json!({"op": "set", "ids": [f.media], "values": {"projection": "equirect"}}));
    f.call("timeline", json!({"op": "create", "name": "m", "rate": "25", "size": [size.0, size.1], "values": {"sphere": sphere}}));
    f.clip = f.call("place", json!({"source": {"media": f.media}, "mode": "append"}))["video"][0].as_str().unwrap().to_string();
    f
}
fn worst(px: &[[f32; 4]], (w, h): (usize, usize), want: impl Fn(f64, f64) -> Option<[f32; 3]>) -> f32 {
    let mut m = 0f32;
    for (i, c) in px.iter().enumerate() {
        let (u, v) = (((i % w) as f64 + 0.5) / w as f64, ((i / w) as f64 + 0.5) / h as f64);
        if let Some(x) = want(u, v) {
            m = m.max((0..3).map(|k| (c[k] - x[k]).abs()).fold(0.0, f32::max))
        }
    }
    m
}
/// A flat view: direction of a place of it.
fn flat(m: &Mat3, fov: f64, shape: f64, u: f64, v: f64) -> V3 {
    let w = 2.0 * (fov.to_radians() * 0.5).tan();
    let d = apply(m, [(u - 0.5) * w, (v - 0.5) * w / shape, 1.0]);
    let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    d.map(|x| x / n)
}
/// "spherical rotation golden": every pixel shows what stands in its direction, over the seam and at the poles.
#[test]
fn a_view_shows_what_stands_there() {
    let f = film("vr-view", (640, 360), false);
    for (yaw, pitch, roll, fov) in [(0.0, 0.0, 0.0, 90.0), (35.0, 0.0, 0.0, 90.0), (180.0, 0.0, 0.0, 70.0), (-150.0, 20.0, 0.0, 100.0), (20.0, 80.0, 0.0, 90.0), (0.0, -90.0, 0.0, 60.0), (60.0, 30.0, 25.0, 45.0), (725.0, 10.0, -90.0, 120.0)] {
        let o = f.call("immersive", json!({"op": "reframe", "clips": [f.clip], "yaw": yaw, "pitch": pitch, "roll": roll, "fov": fov}));
        assert_eq!(o["clips"][0]["is"], "view");
        let m = looks(yaw, pitch, roll);
        let e = worst(&f.picture(0), (640, 360), |u, v| Some(stands(flat(&m, fov, 640.0 / 360.0, u, v))));
        println!("{yaw} {pitch} {roll} {fov}: {e:.4}");
        assert!(e < 0.012, "{yaw} {pitch} {roll} {fov}: {e}");
    }
    // pictures again
    f.call("immersive", json!({"op": "off", "clips": [f.clip]}));
    let e = worst(&f.picture(0), (640, 360), |u, v| (v > 0.06 && v < 0.94).then(|| stands(round(u, 0.5 + (v - 0.5) * 360.0 / 320.0))));
    assert!(e < 0.012, "off: {e}");
    let s = f.call("immersive", json!({"op": "get", "clips": [f.clip]}));
    assert_eq!((s["clips"][0]["is"].as_str(), s["clips"][0]["degrees_around"].as_f64()), (Some("off"), Some(360.0)));
}
/// The view moves by keys; one step takes it back.
#[test]
fn a_view_moves() {
    let f = film("vr-keys", (320, 180), false);
    let n = f.app.engine.doc.position().0;
    f.call("immersive", json!({"op": "reframe", "clips": [f.clip], "yaw": 0, "at": "0f"}));
    f.call("immersive", json!({"op": "reframe", "clips": [f.clip], "yaw": 80, "at": "40f"}));
    for (k, yaw) in [(0, 0.0), (10, 20.0), (20, 40.0), (40, 80.0), (60, 80.0)] {
        let m = looks(yaw, 0.0, 0.0);
        let e = worst(&f.picture(k), (320, 180), |u, v| Some(stands(flat(&m, 90.0, 320.0 / 180.0, u, v))));
        println!("frame {k}: {e:.4}");
        assert!(e < 0.015, "frame {k}: {e}");
    }
    f.undo();
    f.undo();
    assert_eq!(f.app.engine.doc.position().0, n);
    let c = f.clip();
    assert!(c.video.is_empty(), "{:?}", c.video);
}
/// Everything around, turned: the picture is whole, without a seam.
#[test]
fn everything_turned() {
    let f = film("vr-turn", (1024, 512), true);
    for (yaw, pitch, roll) in [(0.0, 0.0, 0.0), (90.0, 0.0, 0.0), (180.0, 0.0, 0.0), (33.0, 40.0, 15.0), (-120.0, -90.0, 0.0)] {
        f.call("immersive", json!({"op": "turn", "clips": [f.clip], "yaw": yaw, "pitch": pitch, "roll": roll}));
        let m = looks(yaw, pitch, roll);
        let e = worst(&f.picture(0), (1024, 512), |u, v| Some(stands(apply(&m, round(u, v)))));
        println!("{yaw} {pitch} {roll}: {e:.4}");
        assert!(e < 0.012, "{yaw} {pitch} {roll}: {e}");
    }
}
/// Half of everything around: what the picture does not hold is not there.
#[test]
fn half_of_everything() {
    let f = film("vr-half", (640, 360), false);
    f.call("media_set", json!({"op": "set", "ids": [f.media], "values": {"projection": "half_equirect"}}));
    f.call("immersive", json!({"op": "reframe", "clips": [f.clip], "yaw": 60, "fov": 90}));
    let m = looks(60.0, 0.0, 0.0);
    let p = f.picture(0);
    let half = |d: V3| round_back(d, 0.5);
    let e = worst(&p, (640, 360), |u, v| {
        let q = half(flat(&m, 90.0, 640.0 / 360.0, u, v));
        (q[0] < 0.985).then(|| stands(round(q[0], q[1])))
    });
    let right = p[180 * 640 + 630];
    println!("half: {e:.4}, beyond {right:?}");
    assert!(e < 0.015 && right[..3].iter().all(|c| *c < 1e-3), "{e} {right:?}");
}
/// Place in a picture of `span` (1 = all the way round) that shows a direction.
fn round_back(d: V3, span: f64) -> [f64; 2] {
    [d[0].atan2(d[2]) / (std::f64::consts::TAU * span) + 0.5, d[1].atan2(d[0].hypot(d[2])) / std::f64::consts::PI + 0.5]
}
/// Flat pictures and titles inside of a 360 picture: where they were put, as wide as they were asked for, and straight when they are looked at.
#[test]
fn flat_in_360() {
    let f = film("vr-place", (1024, 512), true);
    let dir = f.dir.clone();
    let card = dir.join("card.png");
    let (cw, ch) = (320u32, 180u32);
    let px = (0..cw * ch).map(|i| { let (x, y) = (i % cw, i / cw); let edge = x < 8 || y < 8 || x >= cw - 8 || y >= ch - 8; if edge { [1.0, 1.0, 1.0, 1.0] } else { [0.1, 0.9, 0.1, 1.0] } }).collect();
    pn_media::save_image(&card, &pn_media::Image { w: cw, h: ch, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let m = f.call("media_import", json!({"paths": [card]}))["imported"][0]["id"].clone();
    let c = f.call("place", json!({"source": {"media": m}, "mode": "on_top", "at": "0f"}))["video"][0].as_str().unwrap().to_string();
    for (yaw, pitch, roll, fov) in [(0.0, 0.0, 0.0, 40.0), (170.0, 10.0, 0.0, 40.0), (-60.0, 35.0, 20.0, 60.0)] {
        f.call("immersive", json!({"op": "place", "clips": [c], "yaw": yaw, "pitch": pitch, "roll": roll, "fov": fov}));
        let p = f.picture(0);
        let to = {
            // directions of the card: right and down of it, as it hangs
            let m = looks(yaw, pitch, -roll);
            m.inverse()
        };
        let tan = (fov as f64).to_radians() * 0.5;
        let tan = tan.tan();
        let e = worst(&p, (1024, 512), |u, v| {
            let d = apply(&to, round(u, v));
            let (x, y) = (d[0] / d[2] / tan, d[1] / d[2] / tan * 16.0 / 9.0);
            let near = |x: f64| (x.abs() - 1.0).abs() < 0.12;
            match d[2] > 0.0 && x.abs() < 1.2 && y.abs() < 1.2 {
                true if near(x) || near(y) => None,
                true if x.abs() < 1.0 && y.abs() < 1.0 => Some([0.1, 0.9, 0.1]),
                _ => Some(stands(round(u, v))),
            }
        });
        println!("card {yaw} {pitch} {roll} {fov}: {e:.4}");
        assert!(e < 0.02, "{yaw} {pitch} {roll}: {e}");
    }
    // looked at, it is a rectangle again
    f.call("immersive", json!({"op": "place", "clips": [c], "yaw": 25, "pitch": 15, "roll": 0, "fov": 40}));
    let o = pn_gpu::autorelease(|| f.app.call(&pn_commands::Ctx::none(), "immersive", json!({"op": "view", "yaw": 25, "pitch": 15, "fov": 60, "width": 960, "format": "png"}))).unwrap();
    let file = f.dir.join("look.png");
    std::fs::write(&file, &o.images[0].bytes).unwrap();
    let i = pn_media::load_image(&file).unwrap();
    let green = |x: u32, y: u32| { let c = i.px[(y * i.w + x) as usize]; c[1] > 0.7 && c[0] < 0.4 };
    let half = (20f64.to_radians().tan() / 30f64.to_radians().tan() * 480.0) as u32;
    let (cx, cy) = (480, 270);
    assert!(green(cx, cy) && green(cx - half + 20, cy - half * 9 / 16 + 20) && green(cx + half - 20, cy + half * 9 / 16 - 20), "the card in the view");
    assert!(!green(cx - half - 6, cy) && !green(cx + half + 6, cy) && !green(cx, cy - half * 9 / 16 - 6), "beside the card");
    // a title
    let t = f.call("title", json!({"op": "add", "text": "HELLO", "at": "0f", "dur": "20f", "values": {"size": 120, "shadow": false}}));
    let t = t["clip"].as_str().unwrap().to_string();
    f.call("immersive", json!({"op": "place", "clips": [t], "yaw": 90, "pitch": 0, "fov": 80}));
    f.call("edit", json!({"op": "delete", "clips": [c]}));
    let p = f.picture(10);
    let ink: Vec<usize> = p.iter().enumerate().filter(|(i, c)| { let d = stands(round(((i % W) as f64 + 0.5) / W as f64, ((i / W) as f64 + 0.5) / H as f64)); (0..3).map(|k| (c[k] - d[k]).abs()).fold(0.0, f32::max) > 0.2 }).map(|x| x.0).collect();
    let mid = ink.iter().map(|i| (i % W) as f64).sum::<f64>() / ink.len().max(1) as f64 / W as f64;
    println!("title: {} pixels about {mid:.3}", ink.len());
    assert!(ink.len() > 200 && (mid - 0.75).abs() < 0.02, "{} {mid}", ink.len());
}
/// "stitch-safe effects": a blur over the seam is the blur of the same thing in the middle, and what is turned by half a turn is blurred alike; over the poles too.
#[test]
fn effects_go_over_the_seam() {
    let f = film("vr-seam", (1024, 512), true);
    for (kind, params) in [("gaussian_blur", json!({"radius": 60})), ("box_blur", json!({})), ("glow", json!({})), ("sharpen", json!({})), ("soft_focus", json!({}))] {
        let o = f.call("fx", json!({"op": "add", "clips": [f.clip], "type": kind, "values": params}));
        let fx = o["fx"][0].as_str().or(o["effects"][0]["fx"].as_str()).or(o["added"][0].as_str()).unwrap_or_else(|| panic!("{o}")).to_string();
        f.call("immersive", json!({"op": "turn", "clips": [f.clip], "yaw": 0}));
        let a = f.picture(0);
        f.call("immersive", json!({"op": "turn", "clips": [f.clip], "yaw": 180}));
        let b = f.picture(0);
        // what was in the middle is at the seam now: the same pixels, half a picture further
        let mut e = 0f32;
        for y in 0..H {
            for x in 0..W {
                let (p, q) = (a[y * W + x], b[y * W + (x + W / 2) % W]);
                e = e.max((0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f32::max))
            }
        }
        // no step where the last column meets the first one
        let step = (0..H).map(|y| (0..3).map(|k| (a[y * W][k] - a[y * W + W - 1][k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
        println!("{kind}: {e:.4}, step {step:.4}");
        assert!(e < 0.01 && step < 0.012, "{kind}: {e} {step}");
        f.call("fx", json!({"op": "remove", "fxs": [fx]}));
    }
}
/// What cannot be is said, and nothing is changed.
#[test]
fn what_cannot_be_is_said() {
    let f = film("vr-no", (640, 360), false);
    assert!(f.no("immersive", json!({"op": "turn", "clips": [f.clip]})).contains("is a flat timeline"));
    assert!(f.no("immersive", json!({"op": "view", "yaw": 20})).contains("is a flat timeline"));
    assert!(f.no("timeline", json!({"op": "settings", "values": {"sphere": true}})).contains("twice as wide as high"));
    assert!(f.no("immersive", json!({"op": "stereo", "clips": [f.clip], "convergence": 1})).contains("not one of each eye"));
    assert!(f.no("immersive", json!({"op": "reframe", "clips": [f.clip], "fov": 200})).contains("170"));
    f.call("media_set", json!({"op": "set", "ids": [f.media], "values": {"projection": "flat"}}));
    assert!(f.no("immersive", json!({"op": "reframe", "clips": [f.clip], "yaw": 10})).contains("is no 360 picture"));
}
/// A file that says it: both of the ways, read back.
#[test]
fn files_say_it() {
    let dir = std::env::temp_dir().join(format!("pn-vr-files-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let frames: Vec<Vec<u8>> = (0..3).map(|_| recorded::grey((64, 32), |_, _| 0.5)).collect();
    for (name, entry, track, want) in [("v2", pn_demux::around::equirect(false, 0), vec![], "equirect"), ("v1", vec![], pn_demux::around::equirect_uuid(), "equirect"), ("none", vec![], vec![], "")] {
        let p = dir.join(format!("{name}.mov"));
        recorded::Movie { size: (64, 32), entry, track, ..Default::default() }.write(&p, &frames);
        let i = pn_media::probe(&p).unwrap();
        assert_eq!(i.video[0].projection, want, "{name}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
    let _ = Value::Null;
}
/// Exports of a 360 timeline say that they are, in both ways; what comes back is one again. A frame of another shape, and a flat timeline, say nothing.
#[test]
fn exports_say_it() {
    let f = film("vr-out", (512, 256), true);
    f.call("timeline", json!({"op": "set_range", "in": "0", "out": "4f"}));
    let render = |name: &str, set: Value| -> std::path::PathBuf {
        let to = f.dir.join(name);
        let o = f.call("render", json!({"op": "add", "path": to, "settings": set, "start": true}));
        let mut r = Value::Null;
        for _ in 0..12 {
            r = f.call("job", json!({"op": "wait", "job": o["job"], "timeout": 25}));
            if matches!(r["state"].as_str(), Some("done" | "failed")) {
                break;
            }
        }
        assert_eq!(r["state"], "done", "{name}: {r}");
        to
    };
    let projection = |p: &std::path::Path| pn_media::probe(p).unwrap().video[0].projection.clone();
    for name in ["round.mp4"] {
        let p = render(name, json!({"codec": "av1", "audio": "none"}));
        assert_eq!(projection(&p), "equirect", "{name}");
        let d = std::fs::read(&p).unwrap();
        let has = |k: &[u8]| d.windows(k.len()).any(|w| w == k);
        // the boxes of the second version, and the older one that says it in words
        assert!(has(b"sv3d") && has(b"equi") && has(b"GSpherical:Spherical>true"), "{name}");
        // imported it is a 360 picture without a word
        let m = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
        let c = f.call("place", json!({"source": {"media": m}, "mode": "append"}))["video"][0].clone();
        assert_eq!(f.call("immersive", json!({"op": "get", "clips": [c]}))["clips"][0]["degrees_around"], 360.0, "{name}");
        f.undo();
        f.undo();
    }
    assert_eq!(projection(&render("other.mp4", json!({"codec": "av1", "audio": "none", "width": 512, "height": 288}))), "");
    f.call("timeline", json!({"op": "settings", "values": {"sphere": false}}));
    assert_eq!(projection(&render("flat.mp4", json!({"codec": "av1", "audio": "none"}))), "");
}
/// "Equirect viewer": looked at in a direction, as a picture and in the viewer of the app; nothing of the project changes.
#[test]
fn it_is_looked_at() {
    let f = film("vr-look", (1024, 512), true);
    let rev = f.app.engine.doc.revision();
    // the same view as the picture of a flat timeline, which `a_view_shows_what_stands_there` looks at pixel by pixel
    let flat_one = film("vr-look-flat", (640, 360), false);
    let shot = |f: &Film, tool: &str, a: Value| {
        let o = pn_gpu::autorelease(|| f.app.call(&pn_commands::Ctx::none(), tool, a.clone())).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"));
        let p = f.dir.join("view.png");
        std::fs::write(&p, &o.images[0].bytes).unwrap();
        pn_media::load_image(&p).unwrap()
    };
    for (yaw, pitch, fov) in [(0.0, 0.0, 90.0), (170.0, 20.0, 70.0), (-90.0, -60.0, 100.0)] {
        let i = shot(&f, "immersive", json!({"op": "view", "yaw": yaw, "pitch": pitch, "fov": fov, "width": 640, "format": "png"}));
        flat_one.call("immersive", json!({"op": "reframe", "clips": [flat_one.clip], "yaw": yaw, "pitch": pitch, "fov": fov}));
        let j = shot(&flat_one, "frame_get", json!({"op": "frame", "at": ["0f"], "width": 640, "format": "png"}));
        let (w, h) = (i.w as usize, i.h as usize);
        assert_eq!((i.w, i.h), (j.w, j.h));
        let e = i.px.iter().zip(&j.px).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
        println!("view {yaw} {pitch} {fov}: {w}x{h} {e:.4}");
        assert!(e < 0.02, "{yaw} {pitch} {fov}: {e}");
    }
    let look = || f.app.engine.playback.view().look;
    f.call("immersive", json!({"op": "viewer", "yaw": 30, "pitch": -10, "fov": 80}));
    assert_eq!(look(), Some([30.0, -10.0, 80.0]));
    // what is not said stays
    f.call("immersive", json!({"op": "viewer", "yaw": 50}));
    assert_eq!(look(), Some([50.0, -10.0, 80.0]));
    f.call("immersive", json!({"op": "viewer", "on": false}));
    assert!(look().is_none() && f.app.engine.doc.revision() == rev);
}
