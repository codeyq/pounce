//! How photographs are developed: white balance, tone by itself, the ends of the tones, eight colours; of one photo and of a set.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
use cutting::*;
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const W: u32 = 800;
const H: u32 = 400;
/// Above: grey in these reflectances. Below: eight colours at the hues of the mixer.
const GREYS: [f32; 8] = [0.9, 0.6, 0.36, 0.18, 0.09, 0.03, 0.01, 0.004];
const HUES: [f32; 8] = [0.0, 30.0, 60.0, 120.0, 180.0, 240.0, 270.0, 300.0];
fn srgb(v: f32) -> f32 {
    pn_color::Transfer::Srgb.encode(v as f64) as f32
}
fn linear(v: f32) -> f32 {
    pn_color::Transfer::Srgb.decode(v as f64) as f32
}
/// Linear light of a place.
fn card(x: u32, y: u32) -> [f32; 3] {
    let i = (x * 8 / W) as usize;
    if y < H / 2 {
        return [GREYS[i]; 3];
    }
    let h = HUES[i] / 60.0;
    let k = |n: f32| { let k = (n + h).rem_euclid(6.0); 0.25 + 0.45 * (1.0 - (k.min(4.0 - k)).clamp(0.0, 1.0)) };
    [k(5.0), k(3.0), k(1.0)].map(linear)
}
/// The place of a patch: what is seen of the photo, 0 to 1.
fn at(i: usize, colour: bool) -> [f64; 2] {
    [(i as f64 + 0.5) / 8.0, if colour { 0.75 } else { 0.25 }]
}
struct Desk {
    f: Film,
    dir: PathBuf,
    clips: Vec<String>,
}
impl Desk {
    fn new(name: &str, files: impl Fn(&Path) -> Vec<PathBuf>) -> Desk {
        let f = picture_film(&format!("develop-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
        let dir = f.dir.join("photos");
        std::fs::create_dir_all(&dir).unwrap();
        let o = f.call("media_import", json!({"paths": files(&dir)}));
        let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
        let o = f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
        let clips = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
        Desk { f, dir, clips }
    }
    /// As a camera makes JPEGs; `light`: of the card in each of them.
    fn jpegs(name: &str, light: &[[f32; 3]]) -> Desk {
        Desk::new(name, |dir| {
            light.iter().enumerate().map(|(i, l)| {
                let px = (0..W * H).map(|k| { let c = card(k % W, k / W); let v: [f32; 3] = std::array::from_fn(|c_| srgb((c[c_] * l[c_]).min(1.0))); [v[0], v[1], v[2], 1.0] }).collect();
                let p = dir.join(format!("P{i}.jpg"));
                pn_media::save_image(&p, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
                p
            }).collect()
        })
    }
    fn raws(name: &str, light: &[[f32; 3]]) -> Desk {
        Desk::new(name, |dir| {
            light.iter().enumerate().map(|(i, l)| {
                let p = dir.join(format!("R{i}.DNG"));
                dng::write(&p, W, H, "2026:05:04 10:00:00", |x, y| { let c = card(x, y); std::array::from_fn(|k| (c[k] * l[k] * 0.7) as f64) });
                p
            }).collect()
        })
    }
    fn group(&self) {
        self.f.call("grade_group", json!({"op": "add", "clips": self.clips, "timeline": "A"}));
    }
    fn edit(&self, i: usize, values: Value) -> Value {
        self.f.call("photo", json!({"op": "edit", "ids": [self.clips[i]], "values": values}))
    }
    fn out(&self, name: &str) -> Vec<Image> {
        let o = self.f.call("photo", json!({"op": "export", "album": "A", "folder": self.dir.join(name), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        o["photos"].as_array().unwrap().iter().map(|p| pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap()).collect()
    }
}
/// Mean of a patch, in codes.
fn patch(i: &Image, at: [f64; 2]) -> [f32; 3] {
    let (cx, cy) = ((at[0] * i.w as f64) as u32, (at[1] * i.h as f64) as u32);
    let mut s = [0f32; 3];
    for k in 0..1600u32 {
        let p = i.px[((cy + k / 40 - 20) * i.w + cx + k % 40 - 20) as usize];
        (0..3).for_each(|c| s[c] += p[c] / 1600.0)
    }
    s
}
fn colour(c: [f32; 3]) -> f32 {
    c[0].max(c[1]).max(c[2]) - c[0].min(c[1]).min(c[2])
}
fn luma(c: [f32; 3]) -> f32 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
fn decode(d: &Desk, i: usize) -> (u16, i16) {
    let p = d.f.app.project();
    let id: u64 = d.clips[i].strip_prefix("clip:").unwrap().parse().unwrap();
    let c = p.sequences.values().find_map(|s| s.clip(id)).unwrap();
    let r = p.media[&c.media].decode.raw;
    (r.kelvin, r.tint)
}

/// A place that should have no colour has none, in camera RAW and in what a camera made into a picture; a set gets the same, and one step takes it back.
#[test]
fn a_place_without_colour() {
    for (name, warm) in [("warm", [1.25f32, 1.0, 0.62]), ("cold", [0.72, 1.0, 1.3])] {
        for raw in [true, false] {
            let l = warm.map(|v| v * 0.75);
            let d = if raw { Desk::raws(&format!("{name}-raw"), &[l, l]) } else { Desk::jpegs(&format!("{name}-jpeg"), &[l, l]) };
            d.group();
            let state = serde_json::to_string(&*d.f.app.project()).unwrap();
            let was = colour(patch(&d.out("was")[0], at(3, false)));
            assert!(was > 0.08, "{name}, raw {raw}: there is a cast: {was}");
            let o = d.edit(0, json!({"white_balance": at(3, false)}));
            let now = d.out("now");
            println!("{name}, raw {raw}: {was} {:?} {}", patch(&now[0], at(3, false)), o["white_balance"]);
            for (k, i) in now.iter().enumerate() {
                for g in 1..5 {
                    let c = colour(patch(i, at(g, false)));
                    assert!(c < 0.02, "{name}, raw {raw}: photo {k}, grey {g}: {c}");
                }
            }
            assert_eq!(o["white_balance"][0].get("kelvin").is_some(), raw, "{o}");
            d.f.undo();
            assert_eq!(serde_json::to_string(&*d.f.app.project()).unwrap(), state);
        }
    }
}
/// Kinds of light are of camera RAW, as it was shot brings back what was there, and every photo of a set has the same.
#[test]
fn kinds_of_light() {
    let d = Desk::raws("lights", &[[0.8; 3], [0.8; 3], [0.8; 3]]);
    let two = json!(d.clips[..2]);
    d.f.call("grade_group", json!({"op": "add", "clips": two, "timeline": "A"}));
    let was = d.out("was");
    let mut last = f32::MAX;
    for (k, kelvin) in [("shade", 7500), ("cloudy", 6500), ("daylight", 5500), ("fluorescent", 4230), ("tungsten", 2856)] {
        d.edit(1, json!({"white_balance": k}));
        assert_eq!((decode(&d, 0).0, decode(&d, 1).0, decode(&d, 2).0), (kelvin, kelvin, 0), "{k}");
        // developed for a bluer light it is warmer
        let c = patch(&d.out(k)[0], at(2, false));
        assert!(c[0] - c[2] < last, "{k}: {c:?} after {last}");
        last = c[0] - c[2];
    }
    d.edit(0, json!({"white_balance": "as_shot"}));
    assert_eq!(decode(&d, 0), (0, 0));
    let now = d.out("back");
    assert!((0..8).all(|i| (patch(&now[0], at(i, true))[0] - patch(&was[0], at(i, true))[0]).abs() < 0.002));
    let j = Desk::jpegs("lights-jpeg", &[[0.8; 3]]);
    let e = j.f.no("photo", json!({"op": "edit", "album": "A", "values": {"white_balance": "daylight"}}));
    assert!(e.contains("balanced by their camera"), "{e}");
    let e = j.f.no("photo", json!({"op": "edit", "album": "A", "values": {"white_balance": "moonlight"}}));
    assert!(e.contains("daylight, cloudy"), "{e}");
}
/// Whites move the light end, blacks the dark one; the middle stays.
#[test]
fn whites_and_blacks() {
    let d = Desk::jpegs("ends", &[[0.8; 3]]);
    let was = d.out("was");
    let grey = |i: &Image, k: usize| luma(patch(i, at(k, false)));
    for (k, v, at_end) in [("whites", -80i32, 0), ("whites", 80, 0), ("blacks", 80, 7), ("blacks", -80, 7)] {
        d.edit(0, json!({k: v}));
        let now = d.out(&format!("{k}{v}"));
        let by: Vec<f32> = (0..8).map(|i| grey(&now[0], i) - grey(&was[0], i)).collect();
        println!("{k} {v}: {by:.3?}");
        assert!(by[at_end] * v.signum() as f32 > 0.02, "{k} {v}: {by:?}");
        assert!(by[3].abs() < 0.01, "{k} {v}: the middle moves: {by:?}");
        // no tone is turned around
        assert!((1..8).all(|i| grey(&now[0], i) <= grey(&now[0], i - 1) + 1e-3));
        d.edit(0, json!({k: 0}));
    }
    assert!((0..8).all(|i| (grey(&d.out("none")[0], i) - grey(&was[0], i)).abs() < 0.002));
}
/// Each of eight colours by itself; greys stay; the hue curves of the node are what is set, and at nothing they are gone.
#[test]
fn eight_colours() {
    let d = Desk::jpegs("mixer", &[[0.9; 3]]);
    let was = d.out("was");
    let names = ["red", "orange", "yellow", "green", "aqua", "blue", "purple", "magenta"];
    for (n, name) in names.iter().enumerate() {
        for of in ["hue", "saturation", "luminance"] {
            let k = format!("{name}_{of}");
            d.edit(0, json!({&k: -70}));
            let now = d.out(&k);
            let by = |i: usize, c: bool| { let (a, b) = (patch(&now[0], at(i, c)), patch(&was[0], at(i, c))); (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) };
            let all: Vec<f32> = (0..8).map(|i| by(i, true)).collect();
            assert!(all[n] > 0.03, "{k}: {all:.3?}");
            // the opposite ones do not move, and no grey does
            assert!((0..8).filter(|i| { let d = (HUES[*i] - HUES[n]).rem_euclid(360.0); d.min(360.0 - d) > 75.0 }).all(|i| all[i] < 0.012), "{k}: {all:.3?}");
            assert!((0..6).all(|i| by(i, false) < 0.006), "{k}: a grey moves");
            match of {
                "saturation" => assert!(colour(patch(&now[0], at(n, true))) < colour(patch(&was[0], at(n, true))) - 0.03),
                "luminance" => assert!(luma(patch(&now[0], at(n, true))) < luma(patch(&was[0], at(n, true))) - 0.02),
                _ => (),
            }
            d.edit(0, json!({&k: 0}));
        }
    }
    let p = d.f.app.project();
    let c = p.sequences.values().find(|s| s.album).unwrap().video[0].clips[0].clone();
    assert!(c.grade.as_ref().unwrap().nodes.iter().all(|n| !n.bends()), "nothing is left of it");
}
/// A dark photo and a light one get the light that a screen has room for; a set is judged once and stays even; a second time changes nothing.
#[test]
fn tone_by_itself() {
    let d = Desk::jpegs("tone", &[[0.2; 3], [0.25; 3], [1.0; 3]]);
    let two = json!(d.clips[..2]);
    d.f.call("grade_group", json!({"op": "add", "clips": two, "timeline": "A"}));
    let key = |i: &Image| i.px.iter().map(|p| luma([p[0], p[1], p[2]])).sum::<f32>() / i.px.len() as f32;
    let was: Vec<f32> = d.out("was").iter().map(key).collect();
    let o = d.f.call("photo", json!({"op": "tone", "album": "A"}));
    println!("{o:#}");
    let now: Vec<f32> = d.out("now").iter().map(key).collect();
    println!("{was:.3?} {now:.3?}");
    assert_eq!(o["toned"].as_array().unwrap().len(), 2, "a set is judged once");
    assert!(now[0] > was[0] + 0.08 && now[0] < 0.55, "{was:?} {now:?}");
    assert!(now[1] > now[0], "what differs goes on to differ");
    let again = d.f.call("photo", json!({"op": "tone", "album": "A"}));
    assert_eq!(o["toned"], again["toned"]);
}
/// A photo of a building that was taken with the camera tilted up and to the side.
fn tilted(name: &str, turn: [f64; 3]) -> Desk {
    Desk::new(name, |dir| {
        let (w, h) = (1200u32, 800u32);
        // windows of a wall, seen through the projection that `turn` takes back
        let m = pn_render::sizing::turned(turn[0], turn[1], turn[2], 1.0);
        let px = (0..w * h).map(|k| {
            let p = [((k % w) as f64 + 0.5 - 600.0) / 800.0, ((k / w) as f64 + 0.5 - 400.0) / 800.0, 1.0];
            let q = m.apply(p);
            let (x, y) = (q[0] / q[2], q[1] / q[2]);
            let on = (x / 0.19 + 100.0).fract() > 0.35 && (y / 0.23 + 100.0).fract() > 0.35;
            let v = if on { 0.7 } else { 0.25 };
            [v, v * 0.95, v * 0.9, 1.0]
        }).collect();
        let p = dir.join("wall.jpg");
        pn_media::save_image(&p, &Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0).unwrap();
        vec![p]
    })
}
fn turn_of(d: &Desk) -> [f64; 3] {
    let p = d.f.app.project();
    let c = p.sequences.values().find(|s| s.album).unwrap().video[0].clips[0].clone();
    let s = pn_model::schemas::clip_video();
    ["rotation", "pitch", "yaw"].map(|k| c.video.f(s, s.find(k).unwrap(), pn_base::Time::ZERO) as f64)
}
/// Lines that stood or lay in the world do so again, by themselves and by two lines of a person; what is left of the photo has no corner without a picture.
#[test]
fn a_tilted_photo_is_set_upright() {
    for turn in [[2.0, 8.0, 0.0], [-3.0, -6.0, 5.0], [0.0, 0.0, -9.0]] {
        let d = tilted("upright", turn);
        d.edit(0, json!({"upright": "full"}));
        let got = turn_of(&d);
        println!("{turn:?}: {got:?}");
        assert!((0..3).all(|i| (got[i] - turn[i]).abs() < 0.7), "{turn:?}: {got:?}");
        let i = &d.out("full")[0];
        assert!(i.px.iter().all(|p| p[0] > 0.15), "{turn:?}: no corner is empty");
        assert!(i.w > 600 && i.h > 400, "{}x{}", i.w, i.h);
        d.edit(0, json!({"upright": "off"}));
        assert_eq!(turn_of(&d), [0.0; 3]);
        assert_eq!((d.out("off")[0].w, d.out("off")[0].h), (1200, 800), "all of it is back");
    }
    let d = tilted("guided", [0.0, 8.0, 0.0]);
    // two edges that stand in the world: where they lie in the photo
    let back = pn_render::sizing::turned(0.0, 8.0, 0.0, 1.0).inverse();
    let at = |x: f64, y: f64| { let q = back.apply([x, y, 1.0]); [q[0] / q[2] * 800.0 / 1200.0 + 0.5, q[1] / q[2] + 0.5] };
    let line = |x: f64| { let (a, b) = (at(x, -0.3), at(x, 0.3)); [a[0], a[1], b[0], b[1]] };
    d.edit(0, json!({"upright": [line(-0.4), line(0.4)]}));
    let got = turn_of(&d);
    assert!((got[1] - 8.0).abs() < 0.7 && got[0].abs() < 0.5, "{got:?}");
    let plain = Desk::jpegs("nothing straight", &[[0.8; 3]]);
    let e = plain.f.no("photo", json!({"op": "edit", "album": "A", "values": {"upright": "sideways"}}));
    assert!(e.contains("auto, level"), "{e}");
}
/// A look with an amount is of the whole set; none takes it away.
#[test]
fn a_look_with_an_amount() {
    let d = Desk::jpegs("look", &[[0.8; 3], [0.7; 3]]);
    d.group();
    let was = d.out("was");
    d.edit(0, json!({"look": "noir"}));
    let all = d.out("all");
    assert!(all.iter().all(|i| (0..8).all(|k| colour(patch(i, at(k, true))) < 0.03)), "both are black and white");
    d.edit(1, json!({"look_amount": 50}));
    let half = colour(patch(&d.out("half")[0], at(0, true)));
    assert!(half > 0.1 && half < colour(patch(&was[0], at(0, true))) - 0.1, "{half}");
    d.edit(0, json!({"look": ""}));
    assert!((colour(patch(&d.out("none")[0], at(0, true))) - colour(patch(&was[0], at(0, true)))).abs() < 0.003);
    // a film stock expects light: it makes the picture, and a half of it is between the two (as a look over the finished picture it would turn blues to purple)
    d.edit(0, json!({"look": "film_print"}));
    let film = d.out("film");
    let (b, g) = (patch(&film[0], at(5, true)), patch(&film[0], at(3, false)));
    assert!(b[2] > b[0] + 0.1 && colour(g) < 0.04, "blue is blue, grey is grey: {b:?} {g:?}");
    let light = |i: &Image| (0..6).map(|k| luma(patch(i, at(k, false)))).sum::<f32>();
    let far = (light(&film[0]) - light(&was[0])).abs();
    assert!(far < 1.0, "as light as before, about: {far}");
    d.edit(0, json!({"look_amount": 0}));
    let p = d.f.app.project();
    assert!(p.sequences.values().find(|s| s.album).unwrap().video[0].clips.iter().all(|c| c.grade.as_ref().unwrap().pipeline.lut == "builtin:film_print"), "the set has one look");
    d.edit(0, json!({"look": ""}));
    assert!((colour(patch(&d.out("bare")[0], at(0, true))) - colour(patch(&was[0], at(0, true)))).abs() < 0.003);
    let e = d.f.no("photo", json!({"op": "edit", "album": "A", "values": {"look_amount": 40}}));
    assert!(e.contains("has no look"), "{e}");
}
/// For a person who looks: opens a copy of a project (POUNCE_PHOTOS), runs the lines of a file (POUNCE_LINES: {"tool", "args"}, or {"out": "name", "ids": [...], "long": 900}
/// which writes photos), and prints what the commands say and how long they took.
#[test]
#[ignore = "needs a project with photos: POUNCE_PHOTOS=project POUNCE_LINES=file POUNCE_OUT=folder"]
fn look_at_real_photos() {
    let var = |k: &str| PathBuf::from(std::env::var(k).expect(k));
    let d = Desk::jpegs("real", &[[0.8; 3]]);
    let copy = d.dir.join("copy.pounce");
    std::fs::copy(var("POUNCE_PHOTOS"), &copy).unwrap();
    d.f.call("project", json!({"op": "open", "path": copy}));
    for l in std::fs::read_to_string(var("POUNCE_LINES")).unwrap().lines().filter(|l| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(l).unwrap();
        let t = std::time::Instant::now();
        let o = match v["out"].as_str() {
            Some(n) => {
                let mut a = json!({"op": "export", "folder": var("POUNCE_OUT").join(n), "format": "jpeg", "space": "srgb", "metadata": "none", "overwrite": true, "within": {"long": v["long"].as_u64().unwrap_or(900)}, "name": "{n}"});
                for k in ["ids", "album"] {
                    if !v[k].is_null() { a[k] = v[k].clone() }
                }
                d.f.call("photo", a);
                json!(n)
            }
            None => d.f.call(v["tool"].as_str().unwrap(), v["args"].clone()),
        };
        let s = o.to_string();
        println!("{:.2} s  {} -> {}", t.elapsed().as_secs_f32(), l.chars().take(160).collect::<String>(), s.chars().take(700).collect::<String>());
    }
}

/// A lens that shows red larger than green leaves red and cyan edges. What is found of them is a value that takes them back; nothing is found where there are none.
#[test]
fn edges_of_a_lens_are_taken_out() {
    const SIZE: (u32, u32) = (1800, 1200);
    let d = Desk::jpegs("edges", &[[0.8; 3]]);
    let far = (SIZE.0 as f64 * 0.5).hypot(SIZE.1 as f64 * 0.5);
    // grey blocks that lie askew
    let scene = |x: f64, y: f64| {
        let (u, v) = ((x + 0.3 * y) / 61.0, (y - 0.2 * x) / 53.0);
        0.02 + 0.8 * ((u.floor() * 12.9898 + v.floor() * 78.233).sin() * 43758.5453).fract().abs()
    };
    for (red, blue) in [(3.0, -1.5), (0.0, 0.0)] {
        let px = (0..SIZE.0 * SIZE.1).map(|i| {
            let (x, y) = ((i % SIZE.0) as f64 - SIZE.0 as f64 * 0.5, (i / SIZE.0) as f64 - SIZE.1 as f64 * 0.5);
            let of = |px: f64| { let k = 1.0 + px / far; ((0..4).map(|i| scene((x + (i % 2) as f64 * 0.5 + 0.25) / k, (y + (i / 2) as f64 * 0.5 + 0.25) / k)).sum::<f64>() / 4.0) as f32 };
            [of(red), of(0.0), of(blue), 1.0]
        }).collect();
        let p = d.dir.join(format!("LENS_{red}.PNG"));
        std::fs::write(&p, pn_media::encode_image(&Image { w: SIZE.0, h: SIZE.1, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap()).unwrap();
        let o = d.f.call("media_import", json!({"paths": [p]}));
        let album = format!("L{red}");
        d.f.call("photo", json!({"op": "album", "name": album, "ids": [o["imported"][0]["id"]]}));
        let off = |n: &str| {
            let o = d.f.call("photo", json!({"op": "export", "album": album, "folder": d.dir.join(format!("{n}{red}")), "format": "png", "space": "srgb", "metadata": "none"}));
            let i = pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap();
            pn_vision::fringes::find(i.w as usize, i.h as usize, &|x, y| { let p = i.px[y * i.w as usize + x]; [p[0], p[1], p[2]] }).expect("edges")
        };
        let was = off("was");
        assert!((was.red - red).abs() < 0.3 && (was.blue - blue).abs() < 0.3, "{was:?}");
        let v = [was.red, was.blue].map(|p| pn_commands::tools::photo_effects::aberration(p, SIZE.1 as f64));
        d.f.call("photo", json!({"op": "edit", "album": album, "values": {"aberration_red": v[0], "aberration_blue": v[1]}}));
        let now = off("now");
        println!("{was:?} {v:?}\n{now:?}");
        assert!(now.red.abs() < 0.3 && now.blue.abs() < 0.3, "{now:?}");
    }
}

/// The edges of a lens are of each photo: they count as no change, go to no other photo, and are not taken away with what a person did.
#[test]
fn what_a_lens_does_stays_with_its_photo() {
    let d = Desk::jpegs("lens", &[[0.8; 3]]);
    let files: Vec<PathBuf> = (0..2).map(|i| {
        let p = d.dir.join(format!("RAW_{i}.DNG"));
        dng::write(&p, 600, 400, "2026:05:04 10:00:00", |x, y| [0.1 + 0.4 * x as f64 / 600.0, 0.2, 0.1 + 0.3 * y as f64 / 400.0]);
        p
    }).collect();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "R", "ids": ids}));
    let c: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    d.f.call("photo", json!({"op": "auto", "album": "R"}));
    for (i, v) in [20, 5].into_iter().enumerate() {
        d.f.call("photo", json!({"op": "edit", "ids": [c[i]], "values": {"aberration_red": v}}));
    }
    let has = |i: usize, k: &str| {
        let p = d.f.app.project();
        let id = pn_commands::id_of(&json!(c[i])).unwrap();
        let x = p.sequences.values().find_map(|s| s.clip(id).cloned()).unwrap();
        pn_commands::tools::photo_effects::value(&x.fx, k).round()
    };
    let edited = || d.f.call("photo", json!({"op": "list", "album": "R", "text": "edited:yes"}))["photos"].as_array().unwrap().len();
    assert_eq!(edited(), 0);
    d.f.call("photo", json!({"op": "edit", "ids": [c[0]], "values": {"purple_fringe": 40}}));
    assert_eq!(edited(), 1);
    d.f.call("photo", json!({"op": "paste", "ids": [c[1]], "from": c[0]}));
    assert_eq!((has(1, "aberration_red"), has(1, "purple_fringe")), (5.0, 40.0));
    d.f.call("photo", json!({"op": "reset", "ids": [c[0]]}));
    assert_eq!((has(0, "aberration_red"), has(0, "purple_fringe")), (20.0, 0.0));
}

// ------------------------------------------------------------------ the start: as the camera showed it
mod start {
    use pn_color::{Drt, DrtParams, space};
    use pn_commands::tools::photo_like::{Display, Fitted, Grid, Like, fit, lab, patches};

    const W: usize = 400;
    const H: usize = 300;
    fn display() -> Display {
        let s = space("davinci-intermediate");
        Display { space: s, drt: DrtParams::new(Drt::Pounce, s.gamut, space("rec709-g24"), 100.0) }
    }
    /// Scene light of a colour: hue in turns, how much of it there is, how bright.
    fn light(h: f64, s: f64, v: f64) -> [f64; 3] {
        let a = h * std::f64::consts::TAU;
        [0, 1, 2].map(|k| v * (1.0 + s * (a - k as f64 * 2.0944).cos()))
    }
    /// A photo of blocks of colours, all hues between `from` and `to`.
    fn photo(d: &Display, from: f64, to: f64) -> Vec<[f32; 3]> {
        let m = pn_color::Gamut::Rec709.to(d.space.gamut);
        (0..W * H)
            .map(|i| {
                let (x, y) = ((i % W) / 10, (i / W) / 10);
                let (h, v) = (from + (to - from) * x as f64 / 40.0, 0.18 * (2f64).powf(-5.0 + 8.0 * y as f64 / 30.0));
                let s = [0.0, 0.25, 0.5, 0.75][(x * 7 + y * 3) % 4];
                m.apply(light(h, s, v)).map(|v| d.space.tf.encode(v) as f32)
            })
            .collect()
    }
    /// What a camera makes of it: more contrast, greens more yellow, blues deeper, shadows a little warm.
    fn camera() -> Like {
        Like {
            exposure: 1.1,
            y: vec![[0.0, 0.0], [0.15, 0.11], [0.336, 0.336], [0.5, 0.53], [0.7, 0.71], [1.0, 1.0]],
            b: vec![[0.0, 0.0], [0.2, 0.196], [0.4, 0.4], [1.0, 1.0]],
            hue_hue: vec![[0.0, 0.5], [0.2, 0.46], [0.35, 0.42], [0.5, 0.5], [0.65, 0.52], [0.85, 0.5]],
            hue_sat: vec![[0.0, 0.5], [0.3, 0.45], [0.62, 0.62], [0.8, 0.5]],
            ..Default::default()
        }
    }
    /// Light that the other picture shows, where `look` is what was done to it, and what else a camera does by places.
    fn found(ours: &[[f32; 3]], look: &dyn Fn([f32; 3]) -> [f64; 3], place: &(dyn Fn(usize) -> f64 + Sync)) -> Fitted {
        let d = display();
        let theirs: Vec<[f32; 3]> = ours.iter().enumerate().map(|(i, c)| d.drt.render(look(*c).map(|v| d.space.tf.decode(v))).map(|v| (v * place(i)) as f32)).collect();
        fit(&patches(&Grid { w: W, h: H, at: &|i| ours[i] }, &Grid { w: W, h: H, at: &|i| theirs[i] }, d.space), &d)
    }
    /// How far colours are apart: lightness, and hue in degrees where there is one.
    fn apart(a: [f64; 3], b: [f64; 3]) -> (f64, Option<f64>) {
        let h = |v: [f64; 3]| v[2].atan2(v[1]).to_degrees();
        ((a[0] - b[0]).abs(), (a[1].hypot(a[2]).min(b[1].hypot(b[2])) > 8.0).then(|| ((h(a) - h(b) + 540.0).rem_euclid(360.0) - 180.0).abs()))
    }
    fn middle(mut v: Vec<f64>) -> f64 {
        v.sort_by(f64::total_cmp);
        v[v.len() / 2]
    }
    #[test]
    fn tones_and_hues_of_a_camera_are_found() {
        let d = display();
        let ours = photo(&d, 0.0, 1.0);
        let look = camera().graded(d.space);
        // it lightens a corner, and sharpens everywhere
        let f = found(&ours, &look, &|i| (if i % W < 100 && i / W < 100 { 1.25 } else { 1.0 }) * if (i % W) % 10 == 0 { 1.1 } else { 1.0 });
        let now = f.like.graded(d.space);
        let e: Vec<(f64, Option<f64>)> = ours.iter().step_by(37).map(|c| apart(d.lab(now(*c)), d.lab(look(*c)))).collect();
        let (l, h) = (middle(e.iter().map(|x| x.0).collect()), middle(e.iter().filter_map(|x| x.1).collect()));
        println!("{:?}: {l:.2} L, {h:.2} degrees", f.apart);
        assert!(!f.grey && l < 1.0 && h < 1.5, "{l:.2} L and {h:.2} degrees of hue apart");
        // no tone turns around, no point lies below black
        assert!(f.like.y.windows(2).all(|p| p[1][1] > p[0][1]) && f.like.y[0][1] >= 0.0, "{:?}", f.like.y);
        let ramp: Vec<f64> = (0..100).map(|i| d.lab(now([i as f32 / 130.0; 3]))[0]).collect();
        assert!(ramp.windows(2).all(|p| p[1] >= p[0] - 0.05), "{ramp:?}");
    }
    /// What the photo does not show is left as it is: a meadow says nothing of skin.
    #[test]
    fn colours_that_are_not_there_stay() {
        let d = display();
        let look = camera().graded(d.space);
        let f = found(&photo(&d, 0.25, 0.42), &look, &|_| 1.0);
        let m = pn_color::Gamut::Rec709.to(d.space.gamut);
        let now = f.like.graded(d.space);
        let tones = Like { exposure: f.like.exposure, y: f.like.y.clone(), ..Default::default() }.graded(d.space);
        for (what, c) in [("skin", [0.42, 0.24, 0.17]), ("red", [0.5, 0.04, 0.03]), ("blue", [0.03, 0.07, 0.4]), ("grey", [0.18; 3])] {
            let c = m.apply(c.map(|v| v * 0.5)).map(|v| d.space.tf.encode(v) as f32);
            let (a, b) = (d.lab(now(c)), d.lab(tones(c)));
            let (l, h) = apart(a, b);
            println!("{what}: {a:.0?} {b:.0?}");
            assert!(l < 3.0 && h.is_none_or(|h| h < 6.0) && (a[1].hypot(a[2]) - b[1].hypot(b[2])).abs() < 8.0, "{what}: {a:.1?} instead of {b:.1?}");
        }
    }
    /// A picture in black and white, or in brown, says what the tones are. The colours are still there.
    #[test]
    fn black_and_white_takes_no_colours_away() {
        let d = display();
        let ours = photo(&d, 0.0, 1.0);
        let plain = camera().graded(d.space);
        for tint in [[1.0, 1.0, 1.0], [1.12, 1.0, 0.8]] {
            let theirs: Vec<[f32; 3]> = ours.iter().map(|c| {
                let l = d.drt.render(plain(*c).map(|v| d.space.tf.decode(v)));
                let y = 0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2];
                tint.map(|t| (y * t) as f32)
            }).collect();
            let f = fit(&patches(&Grid { w: W, h: H, at: &|i| ours[i] }, &Grid { w: W, h: H, at: &|i| theirs[i] }, d.space), &d);
            assert!(f.grey, "{tint:?}");
            assert!([&f.like.hue_hue, &f.like.hue_sat, &f.like.hue_lum, &f.like.lum_sat].iter().all(|c| c.iter().all(|p| p[1] == 0.5)), "{:?}", f.like);
            let now = f.like.graded(d.space);
            let off = middle((0..ours.len()).step_by(41).map(|i| (d.lab(now(ours[i]))[0] - lab(theirs[i].map(|v| v as f64))[0]).abs()).collect());
            println!("{tint:?}: {off:.2} L");
            assert!(off < 4.0, "{off:.2}");
        }
        assert!(!found(&ours, &plain, &|_| 1.0).grey);
    }
    /// Real files: what is exported after `op=auto` against the picture that the camera stored, in 24 by 16 patches, and the same without it.
    #[test]
    #[ignore = "needs camera RAW files: POUNCE_RAW_SAMPLES=folder"]
    fn photos_are_as_their_cameras_showed_them() {
        use super::*;
        let from = PathBuf::from(std::env::var("POUNCE_RAW_SAMPLES").expect("POUNCE_RAW_SAMPLES"));
        let d = Desk::jpegs("cameras", &[[0.8; 3]]);
        let mut files: Vec<PathBuf> = std::fs::read_dir(&from).unwrap().flat_map(|f| std::fs::read_dir(f.unwrap().path()).into_iter().flatten()).map(|f| f.unwrap().path()).collect();
        files.sort();
        let o = d.f.call("media_import", json!({"paths": files}));
        let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
        d.f.call("photo", json!({"op": "album", "name": "R", "ids": ids}));
        // (the one of film that stands beside them is none of them)
        let mut out = |n: &str| -> Vec<pn_media::Image> {
            let o = d.f.call("photo", json!({"op": "export", "album": "R", "folder": d.dir.join(n), "format": "png", "within": {"long": 900}, "space": "srgb", "metadata": "none"}));
            o["photos"].as_array().unwrap().iter().map(|p| pn_media::load_image(std::path::Path::new(p["path"].as_str().unwrap())).unwrap()).collect()
        };
        let plain = out("plain");
        let t = std::time::Instant::now();
        let o = d.f.call("photo", json!({"op": "auto", "album": "R"}));
        println!("{} photos in {:.1} s\n{}", files.len(), t.elapsed().as_secs_f32(), o["developed"].as_array().unwrap().iter().map(|r| format!("  {r}\n")).collect::<String>());
        let now = out("now");
        let mut bad = vec![];
        for (i, f) in files.iter().enumerate() {
            let cam = pn_media::preview(f, 900).unwrap();
            let of = |m: &pn_media::Image| -> (f64, f64, f64, f64) {
                let mean = |m: &pn_media::Image, x: usize, y: usize| {
                    let (sp, (w, h)) = (space(&m.color_space), (m.w as usize, m.h as usize));
                    let to = sp.gamut.to(pn_color::Gamut::Rec709);
                    let (mut s, mut n) = ([0.0; 3], 0.0);
                    for r in y * h / 16..(y + 1) * h / 16 {
                        for q in x * w / 24..(x + 1) * w / 24 {
                            let l = to.apply([0, 1, 2].map(|k| sp.tf.decode(m.px[r * w + q][k] as f64)));
                            (0..3).for_each(|k| s[k] += l[k]);
                            n += 1.0
                        }
                    }
                    lab(s.map(|v| v / n))
                };
                let e: Vec<(f64, Option<f64>)> = (0..24 * 16).map(|i| apart(mean(m, i % 24, i / 24), mean(&cam, i % 24, i / 24))).collect();
                let at = |mut v: Vec<f64>, k: f64| { v.sort_by(f64::total_cmp); v.get((v.len() as f64 * k) as usize).copied().unwrap_or(0.0) };
                let (l, h): (Vec<f64>, Vec<f64>) = (e.iter().map(|x| x.0).collect(), e.iter().filter_map(|x| x.1).collect());
                (at(l.clone(), 0.5), at(l, 0.9), at(h.clone(), 0.5), at(h, 0.9))
            };
            let (a, b) = (of(&plain[i]), of(&now[i]));
            let name = f.strip_prefix(&from).unwrap().display();
            println!("{name}: L {:.1} (a tenth over {:.1}), hue {:.1} ({:.1}); without: L {:.1}, hue {:.1}", b.0, b.1, b.2, b.3, a.0, a.2);
            if b.0 > 3.0 || b.2 > 4.0 {
                bad.push(name.to_string())
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }
}
