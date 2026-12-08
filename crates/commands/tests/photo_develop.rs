//! How photographs are developed: white balance, tone by itself, the ends of the tones, eight colours; of one photo and of a set.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
use cutting::*;
use pn_model::Project;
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
        let o = f.call("photo", json!({"op": "album", "plain": true, "name": "A", "ids": ids}));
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
            // (but for the jobs of the exports)
            let state = || serde_json::to_string(&Project { queue: vec![], next_id: 0, origins: Default::default(), ..(*d.f.app.project()).clone() }).unwrap();
            let before = state();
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
            assert_eq!(state(), before);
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
/// One colour that was picked: it changes, and what is like it as far as is told; in every photo of a set, whatever the look does afterwards. It is changed, switched off,
/// copied with the colour of the photo, and taken away.
#[test]
fn one_colour_by_itself() {
    let d = Desk::jpegs("point", &[[0.9; 3], [0.8; 3], [0.9; 3]]);
    let two = json!(d.clips[..2]);
    d.f.call("grade_group", json!({"op": "add", "clips": two, "timeline": "A"}));
    let was = d.out("was");
    let by = |now: &Image, was: &Image| -> Vec<f32> { (0..8).map(|i| { let (a, b) = (patch(now, at(i, true)), patch(was, at(i, true))); (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max) }).collect() };
    let o = d.f.call("photo", json!({"op": "point", "ids": [d.clips[0]], "xy": at(5, true), "saturation": -60, "range": 20}));
    let node = o["node"].as_str().unwrap().to_string();
    let now = d.out("now");
    for i in 0..2 {
        let v = by(&now[i], &was[i]);
        println!("{i}: {v:.3?}");
        assert!(v[5] > 0.08 && (0..8).all(|k| k == 5 || v[k] < 0.01), "photo {i}: blue alone: {v:.3?}");
        assert!((0..6).all(|k| (0..3).all(|c| (patch(&now[i], at(k, false))[c] - patch(&was[i], at(k, false))[c]).abs() < 0.006)), "a grey moves");
    }
    assert!(by(&now[2], &was[2]).iter().all(|v| *v < 0.003), "it is of the group");
    // what is next to it, when more is like it
    let change = |v: Value| { let mut a = json!({"op": "point", "ids": [d.clips[0]], "node": node}); a.as_object_mut().unwrap().extend(v.as_object().unwrap().clone()); d.f.call("photo", a) };
    let told = |i: usize| d.f.call("photo", json!({"op": "get", "ids": [d.clips[i]]}))["photos"][0]["colours"].clone();
    let first = told(0);
    change(json!({"range": 100}));
    let wide = by(&d.out("wide")[0], &was[0]);
    println!("{wide:.3?}");
    assert!(wide[6] > 0.04 && wide[1] < 0.01 && wide[3] < 0.01, "purple is like blue, orange and green are not: {wide:.3?}");
    // (there and back is where it was)
    change(json!({"range": 20}));
    assert_eq!(told(0), first);
    // the look of the photo may go anywhere: the colour is the same one
    d.edit(0, json!({"exposure": -1.2, "saturation": 50, "temp": 30}));
    let look = d.out("look");
    change(json!({"saturation": 0}));
    let bare = d.out("bare");
    let v = by(&look[0], &bare[0]);
    assert!(v[5] > 0.06 && (0..8).all(|k| k == 5 || v[k] < 0.012), "{v:.3?}");
    // its colour goes along with what is copied, and off is off
    change(json!({"hue": 50, "luminance": 20}));
    d.f.call("photo", json!({"op": "paste", "ids": [d.clips[2]], "from": d.clips[0], "what": ["color"]}));
    assert_eq!(told(2)[0]["hue"], 50.0, "{}", told(2));
    change(json!({"off": true}));
    assert_eq!(by(&d.out("off")[0], &bare[0]).iter().filter(|v| **v > 0.003).count(), 0);
    change(json!({"remove_it": true}));
    assert!(told(0).is_null(), "{}", told(0));
    let e = d.f.no("photo", json!({"op": "point", "ids": [d.clips[0]], "node": node, "hue": 10}));
    assert!(e.contains("is no colour of these photos") && e.contains(&node), "{e}");
    let e = d.f.no("photo", json!({"op": "point", "ids": [d.clips[0]], "xy": at(3, false)}));
    assert!(e.contains("no colour"), "{e}");
}
fn f32s(v: &[f32]) -> Vec<u8> {
    v.iter().flat_map(|x| x.to_le_bytes()).collect()
}
/// A camera profile (tag, type, count, bytes) that takes so much of the colours: a table with the same for every hue and saturation, and no tones of its own.
fn profile(colour: f32) -> Vec<(u16, u16, u32, Vec<u8>)> {
    let table: Vec<f32> = (0..12).flat_map(|_| [0.0, colour, 1.0]).collect();
    vec![(50936, 2, 0, b"Pale\0".to_vec()), (50940, 11, 4, f32s(&[0.0, 0.0, 1.0, 1.0])), (50981, 4, 3, [6u32, 2, 1].iter().flat_map(|x| x.to_le_bytes()).collect()), (50982, 11, 36, f32s(&table))]
}
/// The same as a file of its own, for a camera or for any.
fn dcp(path: &Path, colour: f32, camera: &str) {
    let mut p = profile(colour);
    if !camera.is_empty() {
        p.insert(0, (50708, 2, 0, format!("{camera}\0").into_bytes()))
    }
    let mut out = b"IIRC\x08\0\0\0".to_vec();
    out.extend((p.len() as u16).to_le_bytes());
    let at = 8 + 2 + p.len() * 12 + 4;
    let mut blob: Vec<u8> = vec![];
    for (tag, kind, n, data) in p {
        out.extend(tag.to_le_bytes());
        out.extend(kind.to_le_bytes());
        out.extend((if n == 0 { data.len() as u32 } else { n }).to_le_bytes());
        out.extend(((at + blob.len()) as u32).to_le_bytes());
        blob.extend(&data)
    }
    out.extend([0; 4]);
    out.extend(blob);
    std::fs::write(path, out).unwrap()
}
/// What a camera is to look like: the profile that a file holds, one that a person has, and none. A set has one; there is more and less of it; what was done to the photo stays.
#[test]
fn a_camera_profile() {
    let d = Desk::new("profile", |dir| {
        (0..2).map(|i| {
            let p = dir.join(format!("R{i}.DNG"));
            dng::write_with(&p, W, H, "2026:05:04 10:00:00", |x, y| card(x, y).map(|v| v as f64 * 0.7), profile(0.0));
            p
        }).collect()
    });
    d.group();
    d.edit(0, json!({"contrast": 10}));
    let was = d.out("was");
    let chroma = |i: &Image| colour(patch(i, at(0, true))) + colour(patch(i, at(5, true)));
    assert!(was.iter().all(|i| chroma(i) > 0.4));
    d.edit(0, json!({"profile": "file"}));
    let file = d.out("file");
    for i in &file {
        println!("{:?} {:?}", patch(i, at(0, true)), patch(i, at(5, true)));
        assert!((0..8).all(|k| colour(patch(i, at(k, true))) < 0.02), "the profile of the file takes all colours");
        // light of 0.18 x 0.7 is that of a display: it has no tones of its own
        let g = patch(i, at(3, false))[1];
        assert!((g - srgb(0.126)).abs() < 0.12, "{g}");
    }
    // half of it is half way to what Pounce makes of the light, and twice of it is as far beyond
    d.edit(1, json!({"profile_amount": 0}));
    let none = chroma(&d.out("none")[0]);
    d.edit(1, json!({"profile_amount": 50}));
    let half = chroma(&d.out("half")[0]);
    d.edit(1, json!({"profile_amount": 200}));
    let over = d.out("over");
    assert!(none > 0.3 && (half - none * 0.5).abs() < 0.04, "{none} {half}");
    let (a, b) = (patch(&was[0], at(0, true)), patch(&over[0], at(0, true)));
    assert!(a[0] > a[2] + 0.1 && b[2] > b[0] + 0.05, "red goes past grey: {a:?} {b:?}");
    // one that a person has: the colours are half as strong
    let p = d.dir.join("mine.dcp");
    dcp(&p, 0.5, "");
    d.edit(0, json!({"profile": p, "look": "noir"}));
    assert!(d.out("noir").iter().all(|i| chroma(i) < 0.05), "a look lies over it");
    d.edit(0, json!({"look": ""}));
    let mine = chroma(&d.out("mine")[1]);
    assert!(mine > 0.1 && mine < 0.75 * chroma(&was[1]), "{mine}");
    d.edit(0, json!({"profile": "neutral"}));
    let back = d.out("back");
    assert!((0..2).all(|i| (0..8).all(|k| (0..3).all(|c| (patch(&back[i], at(k, true))[c] - patch(&was[i], at(k, true))[c]).abs() < 0.004))), "nothing is left of it, and what was done stays");
    let no = |v: Value| d.f.no("photo", json!({"op": "edit", "album": "A", "values": v}));
    assert!(no(json!({"profile_amount": 50})).contains("neutral"), "there is no more or less of none");
    assert!(no(json!({"profile": "camera"})).contains("op=auto"));
    assert!(no(json!({"profile": d.dir.join("R0.JPG")})).len() > 10);
    let j = Desk::jpegs("profile of none", &[[0.8; 3]]);
    assert!(j.f.no("photo", json!({"op": "edit", "album": "A", "values": {"profile": "neutral"}})).contains("camera RAW"));
}
/// A profile goes along with the colours of a photo, onto photos of the camera that it is for; as a photo came in it has none.
#[test]
fn a_profile_is_pasted() {
    let d = Desk::new("pasted profile", |dir| {
        (0..2).map(|i| {
            let p = dir.join(format!("R{i}.DNG"));
            dng::write(&p, W, H, "2026:05:04 10:00:00", |x, y| card(x, y).map(|v| v as f64 * 0.7));
            p
        }).collect()
    });
    let chroma = |i: usize| { let o = d.out("now"); colour(patch(&o[i], at(0, true))) + colour(patch(&o[i], at(5, true))) };
    let paste = |what: Value| d.f.call("photo", json!({"op": "paste", "from": d.clips[0], "ids": [d.clips[1]], "what": what}));
    let (any, other) = (d.dir.join("any.dcp"), d.dir.join("other.dcp"));
    dcp(&any, 0.0, "");
    dcp(&other, 0.0, "Other Maker Z9");
    let was = chroma(1);
    d.edit(0, json!({"profile": any, "profile_amount": 50}));
    paste(json!(["light"]));
    assert_eq!(chroma(1), was, "it is of the colours");
    paste(json!(["all"]));
    assert!(chroma(0) < was - 0.1 && (chroma(0) - chroma(1)).abs() < 0.01, "{} {} {was}", chroma(0), chroma(1));
    d.f.call("photo", json!({"op": "reset", "ids": [d.clips[1]]}));
    assert!((chroma(1) - was).abs() < 0.004);
    d.edit(0, json!({"profile": other, "profile_amount": 100}));
    paste(json!(["color"]));
    assert!(chroma(0) < 0.05 && (chroma(1) - was).abs() < 0.004, "one for another camera stays away");
}
/// As the camera showed it, and without: the brightness stays, and there is more and less of it.
#[test]
fn neutral_is_as_light_as_the_camera() {
    let d = Desk::raws("neutral", &[[0.5; 3]]);
    // (what import finds, made by hand: a stop more light and more contrast)
    d.f.app.engine.doc.edit("start", "", |p| {
        let (seq, c) = { let q = p.sequences.values().find(|q| q.album).unwrap(); (q.id, q.video[0].clips[0].id) };
        pn_model::edit::mutate_grade(p, seq, c, |_| Ok(()))?;
        let n = pn_model::edit::add_node(p, seq, c, pn_model::NodeType::Corrector, 0, false, false)?;
        pn_model::edit::mutate_graph(p, seq, c, n, |g| {
            let n = g.node_mut(n).unwrap();
            n.label = "As the camera showed it".into();
            n.params.set_f(pn_model::schemas::node(), "exposure", 1.0)?;
            n.params.set_f(pn_model::schemas::node(), "saturation", 1.6)
        })
    }).unwrap();
    let see = |n: &str| { let i = &d.out(n)[0]; (luma(patch(i, at(3, false))), colour(patch(i, at(0, true)))) };
    let camera = see("camera");
    d.edit(0, json!({"profile": "neutral"}));
    let neutral = see("neutral");
    assert!((camera.0 - neutral.0).abs() < 0.004 && neutral.1 < camera.1 - 0.05, "{camera:?} {neutral:?}");
    d.edit(0, json!({"profile": "camera"}));
    let again = see("again");
    assert!((camera.0 - again.0).abs() < 1e-3 && (camera.1 - again.1).abs() < 1e-3, "{camera:?} {again:?}");
    d.edit(0, json!({"profile_amount": 200}));
    let twice = see("twice");
    assert!((twice.0 - camera.0).abs() < 0.006 && twice.1 > camera.1 + 0.012, "more of its colours, as light as before: {camera:?} {twice:?}");
    d.edit(0, json!({"profile_amount": 100}));
    let whole = see("whole");
    assert!((camera.0 - whole.0).abs() < 1e-3 && (camera.1 - whole.1).abs() < 1e-3, "{camera:?} {whole:?}");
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
            // (a pixel is the mean of nine places: a camera has no steps in a line that leans)
            let on = |i: u32| {
                let p = [((k % w) as f64 + (i % 3) as f64 / 3.0 + 1.0 / 6.0 - 600.0) / 800.0, ((k / w) as f64 + (i / 3) as f64 / 3.0 + 1.0 / 6.0 - 400.0) / 800.0, 1.0];
                let q = m.apply(p);
                let (x, y) = (q[0] / q[2], q[1] / q[2]);
                (x / 0.19 + 100.0).fract() > 0.35 && (y / 0.23 + 100.0).fract() > 0.35
            };
            let v = 0.25 + 0.05 * (0..9).filter(|i| on(*i)).count() as f32;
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
    // they are kept with the photo, until it is set upright another way; one alone straightens
    let told = || d.f.call("photo", json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["upright"].clone();
    assert_eq!(told().as_array().map(Vec::len), Some(2));
    d.edit(0, json!({"upright": [[0.3, 0.2, 0.33, 0.8]]}));
    let got = turn_of(&d);
    assert!(got[0].abs() > 1.0 && got[1..] == [0.0, 0.0] && told().as_array().map(Vec::len) == Some(1), "{got:?}");
    d.edit(0, json!({"upright": "off"}));
    assert!(told().is_null() && turn_of(&d) == [0.0; 3]);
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
    // more than all of it goes past grey
    d.edit(1, json!({"look_amount": 200}));
    let (a, b) = (patch(&was[0], at(0, true)), patch(&d.out("over")[0], at(0, true)));
    assert!(a[0] > a[2] + 0.1 && b[2] > b[0] + 0.05, "{a:?} {b:?}");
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
        d.f.call("photo", json!({"op": "album", "plain": true, "name": album, "ids": [o["imported"][0]["id"]]}));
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

/// Until camera RAW is developed the picture of its camera stands in, with what was done to the photo: both look alike, from dark to light and in colour.
#[test]
fn an_edited_photo_looks_the_same_from_the_first() {
    use half::f16;
    let d = Desk::jpegs("first", &[[0.8; 3]]);
    let (w, h) = (1200usize, 800usize);
    // seven stops across, in rows of other colours
    let see = |i: usize| -> [f32; 3] {
        let v = 0.9 * (((i % w) / 100) as f32 * 0.62 - 6.8).exp2();
        let k = [[1.0, 1.0, 1.0], [1.25, 0.95, 0.75], [0.8, 1.0, 1.3], [0.9, 1.1, 0.7]][i / w / 200];
        k.map(|k| v * k)
    };
    // what the camera made of it: two stops more, with more contrast than Pounce's
    let drt = pn_color::DrtParams::new(pn_color::Drt::Pounce, pn_color::Gamut::Rec2020, pn_color::space("rec709-g24"), 100.0).contrast(1.15);
    let px = (0..w * h).map(|i| { let c = drt.render(see(i).map(|v| v as f64 * 4.0)).map(|v| pn_color::Transfer::Srgb.encode(v) as f32); [c[0], c[1], c[2], 1.0] }).collect();
    let dng = pn_media::Dng { preview: Some(Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() }), ..Default::default() };
    let f = d.dir.join("FIRST.dng");
    std::fs::write(&f, pn_media::dng(&pn_media::Light { w, h, px: (0..w * h).map(|i| see(i).map(f16::from_f32)).collect(), full: 1.0, kelvin: 5500.0, tint: 0.0 }, &dng).unwrap()).unwrap();
    let m = d.f.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let o = d.f.call("photo", json!({"op": "album", "name": "F", "ids": [m]}));
    d.f.call("photo", json!({"op": "auto", "album": "F"}));
    let album: u64 = o["album"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap();
    for values in [json!({"exposure": 0.0}), json!({"exposure": 0.6}), json!({"exposure": -0.8, "contrast": 20}), json!({"exposure": 0.4, "highlights": -60, "shadows": 40})] {
        d.f.call("photo", json!({"op": "edit", "album": "F", "values": values}));
        let p = d.f.app.project();
        let s = p.seq(album).unwrap().clone();
        let c = s.video[0].clips[0].clone();
        let picture = |p: &pn_model::ProjectRef, s: &pn_model::SequenceRef| {
            let o = pn_render::RenderOpts { output: Some("srgb".into()), peak_nits: Some(100.0), ..pn_render::RenderOpts::new(600, 400) };
            d.f.app.engine.picture_in(&pn_render::Plan::build(p, s, c.start, &o), pn_gpu::fmt::RGBA16F).unwrap().image
        };
        let last = picture(&p, &s);
        let (q, t) = pn_engine::photos::stand_in(&p, &s, &[(c.id, c.media, None)], false).unwrap();
        let first = picture(&q, &t);
        let of = |i: &Image, k: usize| patch(i, [((k % 12) as f64 + 0.5) / 12.0, ((k / 12) as f64 + 0.5) / 4.0]);
        let off: Vec<f32> = (0..48).map(|k| { let (a, b) = (of(&first, k), of(&last, k)); (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max) }).collect();
        let (mean, most) = (off.iter().sum::<f32>() / 48.0, off.iter().cloned().fold(0.0, f32::max));
        println!("{values}: {mean:.4} in the mean, {most:.4} at the most");
        assert!(mean < 0.02 && most < 0.07, "{values}: {mean} {most} {off:.2?}");
    }
}
/// Highlights and shadows of a photo move what lies between white and black: those stay, and no tone turns around.
#[test]
fn white_and_black_stay() {
    let d = Desk::jpegs("stay", &[[1.0; 3]]);
    let px = (0..W * H).map(|i| { let v = (i % W) as f32 / (W - 1) as f32; [v, v, v, 1.0] }).collect();
    let p = d.dir.join("RAMP.PNG");
    std::fs::write(&p, pn_media::encode_image(&Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let o = d.f.call("photo", json!({"op": "album", "name": "R", "ids": [m]}));
    let c = o["added"][0]["clip"].clone();
    let tones = |v: Value| -> Vec<f32> {
        d.f.call("photo", json!({"op": "edit", "ids": [c], "values": v}));
        let o = d.f.call("photo", json!({"op": "export", "ids": [c], "folder": d.dir.join("ramp"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        let i = pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap();
        (0..W).map(|x| i.px[(H / 2 * W + x) as usize][1]).collect()
    };
    let was = tones(json!({"exposure": 0.0}));
    let at = |v: &[f32], code: f32| v[(code * (W - 1) as f32) as usize];
    for (h, s) in [(-100i32, 0i32), (100, 0), (0, 100), (0, -100), (-100, 100), (100, -100)] {
        let now = tones(json!({"highlights": h, "shadows": s}));
        assert!((now[W as usize - 1] - was[W as usize - 1]).abs() < 0.01, "{h} {s}: white is {}", now[W as usize - 1]);
        assert!(at(&now, 0.02) - at(&was, 0.02) < 0.012, "{h} {s}: black is {} and was {}", at(&now, 0.02), at(&was, 0.02));
        // (the mean of some: what is written is dithered)
        let even: Vec<f32> = now.windows(8).map(|w| w.iter().sum::<f32>() / 8.0).collect();
        let back: Vec<String> = even.windows(2).enumerate().filter(|(_, w)| w[1] < w[0] - 0.0015).map(|(i, w)| format!("{i}: {:.4} {:.4}", w[0], w[1])).collect();
        assert!(back.is_empty(), "{h} {s}: a tone turns around: {:?}", &back[..back.len().min(8)]);
        if h != 0 { assert!((at(&now, 0.75) - at(&was, 0.75)) * h.signum() as f32 > 0.04, "{h}: {} {}", at(&now, 0.75), at(&was, 0.75)) }
        if s != 0 { assert!((at(&now, 0.2) - at(&was, 0.2)) * s.signum() as f32 > 0.04, "{s}: {} {}", at(&now, 0.2), at(&was, 0.2)) }
    }
    // (nothing is left of them)
    tones(json!({"highlights": 0, "shadows": 0}));
    assert_eq!(tones(json!({"exposure": 0.0})), was);
}
/// A picture of these codes in an album of its own, and what is exported of it with other values.
fn drawn(d: &Desk, name: &str, see: impl Fn(u32, u32) -> [f32; 3]) -> (Value, impl Fn(Value) -> Image) {
    let px = (0..W * H).map(|i| { let c = see(i % W, i / W); [c[0], c[1], c[2], 1.0] }).collect();
    let p = d.dir.join(format!("{name}.PNG"));
    std::fs::write(&p, pn_media::encode_image(&Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let c = d.f.call("photo", json!({"op": "album", "name": name, "ids": [m]}))["added"][0]["clip"].clone();
    let clip = c.clone();
    (clip, move |v: Value| {
        d.f.call("photo", json!({"op": "edit", "ids": [c], "values": v}));
        let o = d.f.call("photo", json!({"op": "export", "ids": [c], "folder": d.dir.join("drawn"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap()
    })
}
/// A dark wood under a bright sky stays dark: lighter it would lie in a haze.
#[test]
fn a_dark_wood_under_a_bright_sky_keeps_its_contrast() {
    let d = Desk::jpegs("wood", &[[1.0; 3]]);
    let (c, _) = drawn(&d, "WOOD", |x, y| if y < 110 { [0.84, 0.88, 0.92] } else { let n = ((x * 7 + y * 13) % 17) as f32 / 17.0; [0.10 + 0.14 * n, 0.17 + 0.16 * n, 0.12 + 0.08 * n] });
    let o = d.f.call("photo", json!({"op": "tone", "ids": [c]}));
    let v = &o["toned"][0]["values"];
    assert!(v["exposure"].as_f64().unwrap() <= 0.3, "{v}");
}
/// What has less of a colour beside an edge than around it, as a camera leaves it, changes as much: nothing glows around branches before a sky that is made darker.
#[test]
fn a_darker_sky_leaves_no_hem_around_branches() {
    let d = Desk::jpegs("hem", &[[1.0; 3]]);
    let sky = [0.66f32, 0.74, 0.88];
    // branches of three pixels, every fifty; a pixel beside them the sky has two thirds of its colour
    let (_, out) = drawn(&d, "HEM", |x, _| {
        let far = ((x % 50) as i32 - 25).abs();
        let y = luma(sky);
        if far < 2 { [0.10, 0.09, 0.08] } else if far < 3 { sky.map(|v| y + (v - y) * 0.62) } else { sky }
    });
    let was = out(json!({"exposure": 0.0}));
    let now = out(json!({"blue_luminance": -100, "aqua_luminance": -100}));
    let at = |i: &Image, off: u32| { let v: Vec<f32> = (4..12).map(|k| luma([0, 1, 2].map(|c| i.px[(200 * W + k * 50 + 25 + off) as usize][c]))).collect(); v.iter().sum::<f32>() / v.len() as f32 };
    println!("sky {:.3} > {:.3}, beside a branch {:.3} > {:.3}", at(&was, 20), at(&now, 20), at(&was, 2), at(&now, 2));
    assert!(at(&was, 20) - at(&now, 20) > 0.1, "the sky gets darker");
    assert!(at(&now, 2) - at(&now, 20) < 0.03, "{} {}", at(&now, 2), at(&now, 20));
}
/// A colour is taken in the light and in the shade; what is paler or of another colour stays.
#[test]
fn a_colour_goes_on_in_the_shade() {
    let d = Desk::jpegs("shade", &[[1.0; 3]]);
    // a yellow bin in the sun, in half and in deep shade; a brown fence; a pale wall
    let of = |k: f32, c: [f32; 3]| c.map(|v| srgb(linear(v) * k));
    let (c, out) = drawn(&d, "SHADE", |x, _| match x * 5 / W { 0 => of(1.0, [0.85, 0.80, 0.12]), 1 => of(0.35, [0.85, 0.80, 0.12]), 2 => of(0.14, [0.85, 0.80, 0.12]), 3 => [0.45, 0.28, 0.16], _ => [0.80, 0.79, 0.70] });
    let was = out(json!({"exposure": 0.0}));
    d.f.call("photo", json!({"op": "point", "ids": [c], "xy": [0.1, 0.5], "hue": -80}));
    let now = out(json!({"exposure": 0.0}));
    let off: Vec<f32> = (0..5).map(|k| { let at = [(k as f64 + 0.5) / 5.0, 0.5]; let (a, b) = (patch(&was, at), patch(&now, at)); (a[1] - b[1]).abs() / a[1] }).collect();
    println!("{off:.3?}");
    assert!(off[..3].iter().all(|v| *v > 0.2), "{off:?}");
    assert!(off[3..].iter().all(|v| *v < 0.02), "{off:?}");
}
/// The white balance is found by what is grey as it was shot, once: the clouds of a lake under a blue sky (iPhone) turned turquoise.
#[test]
#[ignore = "needs media/photos"]
fn clouds_over_a_lake_stay_white() {
    let d = Desk::jpegs("clouds", &[[1.0; 3]]);
    let m = d.f.call("media_import", json!({"paths": [Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos/4264.dng")]}))["imported"][0]["id"].clone();
    let c = d.f.call("photo", json!({"op": "album", "name": "C", "ids": [m]}))["added"][0]["clip"].clone();
    d.f.call("photo", json!({"op": "auto", "ids": [c]}));
    let out = || { let o = d.f.call("photo", json!({"op": "export", "ids": [c], "folder": d.dir.join("clouds"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true, "within": {"long": 800}})); pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap() };
    // how much green lies over the mean of red and blue, in the cloud
    let green = |i: &Image| { let p = patch(i, [0.5, 0.08]); p[1] - 0.5 * (p[0] + p[2]) };
    let was = green(&out());
    d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"white_balance": "auto"}}));
    let now = green(&out());
    println!("{was:.3} {now:.3}");
    assert!((now - was).abs() < 0.03, "{was} {now}");
}
/// Judge 41, eye 7, #3, on the photos it was seen on: where nothing is surely grey Auto leaves them as they were shot, also the blue evening over the woods (7823): what
/// told its blue light from blue things took lakes and clear skies for a blue light too (judge 45b).
#[test]
#[ignore = "needs media/photos"]
fn the_light_of_ten_photos() {
    let d = Desk::jpegs("ten", &[[1.0; 3]]);
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
    let files: Vec<PathBuf> = ["4264.dng", "5283.orf", "6123.raf", "6232.arw", "6235.arw", "6404.cr3", "6885.nef", "6886.nef", "6887.nef", "7823.dng"].iter().map(|n| dir.join(n)).collect();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<Value> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    let o = d.f.call("photo", json!({"op": "album", "plain": true, "name": "T", "ids": ids}));
    let clips: Vec<Value> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].clone()).collect();
    // (as their cameras showed them, which is how photos come in)
    d.f.call("photo", json!({"op": "auto", "ids": clips}));
    d.f.call("photo", json!({"op": "edit", "ids": clips, "values": {"white_balance": "auto"}}));
    let p = d.f.app.project();
    for m in p.media.values().filter(|m| m.is_raw_photo()) {
        let shot: f64 = m.info.meta["raw.kelvin"].parse().unwrap();
        let r = m.decode.raw;
        let by = if r.kelvin == 0 { 0.0 } else { 1e6 / shot - 1e6 / r.kelvin as f64 };
        println!("{} {shot} K {} {} ({by:.1} mired)", m.name, r.kelvin, r.tint);
        match m.name.as_str() {
            "7823.dng" | "6232.arw" | "6235.arw" | "6885.nef" | "6886.nef" | "6887.nef" => assert_eq!(r.kelvin, 0, "{}", m.name),
            _ => assert!(by.abs() < 8.0, "{} {by}", m.name),
        }
    }
}
/// Haze that is taken out takes nothing dark along that stands before a bright sky; and every ten of it, also of haze that is added, change about as much.
#[test]
fn haze_is_taken_out_evenly() {
    let d = Desk::jpegs("haze", &[[1.0; 3]]);
    // a sky, hills in the haze below it, and a chimney of red bricks before the sky
    let see = |x: u32, y: u32| -> [f32; 3] {
        let far = 1.0 - ((y as f32 - 200.0) / 200.0).clamp(0.0, 1.0);
        match (x, y) {
            (380..430, 60..) => [0.42, 0.16, 0.12],
            (_, ..200) => [0.80, 0.86, 0.92],
            _ => std::array::from_fn(|k| [0.16, 0.22, 0.10][k] * (1.0 - 0.75 * far) + [0.72, 0.78, 0.84][k] * 0.75 * far + if (x / 8 + y / 8) % 2 == 0 { 0.03 } else { 0.0 }),
        }
    };
    let px = (0..W * H).map(|i| { let c = see(i % W, i / W); [c[0], c[1], c[2], 1.0] }).collect();
    let p = d.dir.join("HAZE.PNG");
    std::fs::write(&p, pn_media::encode_image(&Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let c = d.f.call("photo", json!({"op": "album", "name": "H", "ids": [m]}))["added"][0]["clip"].clone();
    let out = |v: Value| -> Image {
        d.f.call("photo", json!({"op": "edit", "ids": [c], "values": v}));
        let o = d.f.call("photo", json!({"op": "export", "ids": [c], "folder": d.dir.join("haze"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap()
    };
    let all: Vec<Image> = (-10..=10).map(|k| out(json!({"dehaze": k * 10}))).collect();
    let chimney = |i: &Image| [0.2, 0.3, 0.45].map(|y| patch(i, [405.0 / W as f64, y]));
    for (a, b) in chimney(&all[10]).iter().zip(chimney(&all[16])) {
        assert!(luma(b) > luma(*a) * 0.6 && b[0] - b[1] < (a[0] - a[1]) * 1.35, "the chimney was {a:?} and is {b:?}");
    }
    let apart = |a: &Image, b: &Image| a.px.iter().zip(&b.px).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).sum::<f32>() / 3.0).sum::<f32>() / a.px.len() as f32 * 255.0;
    let steps: Vec<f32> = all.windows(2).map(|w| apart(&w[0], &w[1])).collect();
    println!("{steps:.2?}");
    for side in [&steps[..10], &steps[10..]] {
        let (lo, hi) = side.iter().fold((f32::MAX, 0f32), |m, s| (m.0.min(*s), m.1.max(*s)));
        assert!(hi < 3.0 * lo, "{side:.2?}");
    }
    assert!(steps[9] < 2.0 * steps[10], "ten less of it is as much as ten more: {} {}", steps[9], steps[10]);
    // and the hills in the haze get their contrast back
    let rough = |i: &Image| { let a = |x: u32| luma([0, 1, 2].map(|k| i.px[(230 * W + x) as usize][k])); (100..300).map(|x| (a(x + 8) - a(x)).abs()).sum::<f32>() };
    assert!(rough(&all[20]) > 1.2 * rough(&all[10]), "{} {}", rough(&all[10]), rough(&all[20]));
}
/// Clarity and texture make more of detail and leave nothing beside an edge: no dark sky around a chimney, no white rim.
#[test]
fn detail_has_no_halo() {
    let d = Desk::jpegs("halo", &[[1.0; 3]]);
    let see = |x: u32, y: u32| -> f32 { let n = ((x as f32 * 12.9898 + y as f32 * 78.233).sin() * 43758.547).fract().abs(); if (350..450).contains(&x) && y > 80 { 0.25 + 0.06 * ((x / 6 + y / 6) % 2) as f32 } else { 0.78 + 0.004 * n } };
    let px = (0..W * H).map(|i| { let v = see(i % W, i / W); [v, v, v, 1.0] }).collect();
    let p = d.dir.join("HALO.PNG");
    std::fs::write(&p, pn_media::encode_image(&Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap()).unwrap();
    let m = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let c = d.f.call("photo", json!({"op": "album", "name": "H", "ids": [m]}))["added"][0]["clip"].clone();
    let out = |v: Value| -> Image {
        d.f.call("photo", json!({"op": "edit", "ids": [c], "values": v}));
        let o = d.f.call("photo", json!({"op": "export", "ids": [c], "folder": d.dir.join("halo"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap()
    };
    let was = out(json!({"exposure": 0.0}));
    for v in [json!({"clarity": 80, "texture": 0}), json!({"clarity": 0, "texture": 80})] {
        let now = out(v.clone());
        // the sky beside it, from one pixel to a tenth of the photo
        let beside: Vec<f32> = [2u32, 4, 8, 15, 30, 60].iter().map(|k| { let mean = |i: &Image| (200..260).map(|y| i.px[(y * W + 349 - k) as usize][1]).sum::<f32>() / 60.0; mean(&now) - mean(&was) }).collect();
        println!("{v}: {beside:.4?}");
        assert!(beside[0].abs() < 0.02 && beside[1..].iter().all(|x| x.abs() < 0.01), "{v}: {beside:.4?}");
        let rough = |i: &Image| (200..260u32).map(|y| (370..430u32).map(|x| (i.px[(y * W + x + 6) as usize][1] - i.px[(y * W + x) as usize][1]).abs()).sum::<f32>()).sum::<f32>() / 3600.0;
        assert!(rough(&now) > 1.2 * rough(&was), "{v}: {} {}", rough(&was), rough(&now));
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
    let o = d.f.call("photo", json!({"op": "album", "plain": true, "name": "R", "ids": ids}));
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
        let mut files: Vec<PathBuf> = std::fs::read_dir(&from).unwrap().flat_map(|f| std::fs::read_dir(f.unwrap().path()).into_iter().flatten()).map(|f| f.unwrap().path()).collect();
        files.sort();
        let mut bad = vec![];
        for f in &files {
            // (one after the other, each with a program of its own: sixty million pixels take their memory)
            let d = Desk::jpegs("cameras", &[[0.8; 3]]);
            let o = d.f.call("media_import", json!({"paths": [f]}));
            d.f.call("photo", json!({"op": "album", "plain": true, "name": "R", "ids": [o["imported"][0]["id"]]}));
            let out = |n: &str| -> pn_media::Image {
                let o = d.f.call("photo", json!({"op": "export", "album": "R", "folder": d.dir.join(n), "format": "png", "within": {"long": 900}, "space": "srgb", "metadata": "none"}));
                pn_media::load_image(std::path::Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap()
            };
            let plain = out("plain");
            d.f.call("photo", json!({"op": "auto", "album": "R"}));
            let now = out("now");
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
            let (a, b) = (of(&plain), of(&now));
            let name = f.strip_prefix(&from).unwrap().display();
            println!("{name}: L {:.1} (a tenth over {:.1}), hue {:.1} ({:.1}); without: L {:.1}, hue {:.1}", b.0, b.1, b.2, b.3, a.0, a.2);
            if b.0 > 3.0 || b.2 > 4.0 {
                bad.push(name.to_string())
            }
        }
        assert!(bad.is_empty(), "{bad:?}");
    }
}
/// A profile goes along with the colours that are copied, and goes back with them; of a profile that each file holds each photo has its own.
#[test]
fn a_profile_is_copied_with_the_colours() {
    let d = Desk::new("profile-paste", |dir| {
        (0..3).map(|i| {
            let p = dir.join(format!("R{i}.DNG"));
            dng::write_with(&p, W, H, "2026:05:04 10:00:00", |x, y| card(x, y).map(|v| v as f64 * 0.7), profile(if i == 2 { 0.5 } else { 0.0 }));
            p
        }).collect()
    });
    let chroma = |i: &Image| colour(patch(i, at(0, true))) + colour(patch(i, at(5, true)));
    let was: Vec<f32> = d.out("was").iter().map(chroma).collect();
    d.edit(0, json!({"profile": "file"}));
    let paste = |what: Value| d.f.call("photo", json!({"op": "paste", "from": d.clips[0], "ids": [d.clips[1], d.clips[2]], "what": what}));
    paste(json!(["light"]));
    assert!((chroma(&d.out("light")[1]) - was[1]).abs() < 0.01, "it is of the colours");
    paste(json!(["color"]));
    let now: Vec<f32> = d.out("now").iter().map(chroma).collect();
    assert!(now[0] < 0.05 && now[1] < 0.05 && now[2] > 0.1 && now[2] < 0.8 * was[2], "{was:?} {now:?}");
    // (neither has a picture of its camera to begin by: it keeps the profile that it has)
    d.f.call("photo", json!({"op": "reset", "ids": [d.clips[1]]}));
    d.edit(0, json!({"profile": "neutral"}));
    paste(json!(["color"]));
    let back: Vec<f32> = d.out("back").iter().map(chroma).collect();
    assert!((0..3).all(|i| (back[i] - was[i]).abs() < 0.02), "{was:?} {back:?}");
}
/// Lightness, chroma and hue (degrees) of codes of sRGB, in L*a*b*.
fn lch(c: [f32; 3]) -> [f32; 3] {
    let l = c.map(|v| linear(v) as f64);
    let m = pn_color::Gamut::Rec709.to_xyz().apply(l);
    let w = pn_color::white_xyz(pn_color::Gamut::Rec709.white());
    let f = [0, 1, 2].map(|i| { let t = m[i] / w[i]; if t > 0.008856 { t.cbrt() } else { 7.787 * t + 16.0 / 116.0 } });
    let (a, b) = (500.0 * (f[0] - f[1]), 200.0 * (f[1] - f[2]));
    [(116.0 * f[1] - 16.0) as f32, a.hypot(b) as f32, b.atan2(a).to_degrees() as f32]
}
/// Skin of people in pictures that cameras made (measured in their photographs), a blue suit, a pale sky, white.
const PEOPLE: [[u8; 3]; 8] = [[202, 146, 103], [248, 203, 184], [183, 120, 102], [110, 70, 52], [233, 167, 147], [0, 90, 155], [160, 184, 206], [250, 250, 250]];
fn people(x: u32, _: u32) -> [f32; 3] {
    PEOPLE[(x * 8 / W) as usize].map(|v| v as f32 / 255.0)
}
/// Exposure and contrast of a picture turn no hue and burn no skin; vibrance is of the suit and of the sky more than of skin.
#[test]
fn skin_keeps_its_hue() {
    let d = Desk::jpegs("skin", &[[1.0; 3]]);
    let (_, out) = drawn(&d, "SKIN", people);
    let of = |v: Value| -> Vec<[f32; 3]> { let i = out(v); (0..8).map(|k| lch(patch(&i, at(k, false)))).collect() };
    let was = of(json!({"exposure": 0}));
    let mut bad = vec![];
    for (v, chroma) in [(json!({"exposure": 1}), 1.2), (json!({"exposure": -1, "contrast": 0}), 1.22), (json!({"exposure": 0, "contrast": 30}), 1.2), (json!({"contrast": 60}), 1.3), (json!({"contrast": -40}), 1.1)] {
        let now = of(v.clone());
        for k in 0..5 {
            let turned = (now[k][2] - was[k][2] + 180.0).rem_euclid(360.0) - 180.0;
            println!("{v} {k}: {:.1?} -> {:.1?}", was[k], now[k]);
            // (next to white there is no hue)
            if now[k][1] > 8.0 && turned.abs() > 5.0 || now[k][1] > was[k][1] * chroma || (now[k][0] - was[k][0]).abs() < 0.3 && k != 1 { bad.push(format!("{v} {k}: {:.1?} -> {:.1?}", was[k], now[k])) }
        }
        assert!(now[7][0] > 95.0, "{v}: white is {:?}", now[7]);
    }
    let now = of(json!({"contrast": 0, "color_boost": 60}));
    let more = |k: usize| now[k][1] / was[k][1];
    println!("vibrance {:.2?}", (0..7).map(more).collect::<Vec<_>>());
    (0..5).filter(|k| !(1.0..1.17).contains(&more(*k))).for_each(|k| bad.push(format!("vibrance {k}: {:.2}", more(k))));
    assert!(bad.is_empty(), "{bad:#?}");
    assert!(more(5) > 1.04 && more(6) > 1.25, "suit {:.2}, sky {:.2}", more(5), more(6));
    // nothing is left of them
    let back = of(json!({"color_boost": 0}));
    assert_eq!(back, was);
}
/// What is white on purpose stays white by automatic tone: the background of a studio, a white sky.
#[test]
fn automatic_tone_leaves_white_white() {
    let d = Desk::jpegs("white", &[[1.0; 3]]);
    // somebody in dark blue before a white wall; three people before a white sky and a pale house
    let studio = |x: u32, y: u32| if (300..500).contains(&x) && y > 60 { if y < 150 { [0.72, 0.5, 0.42] } else { [0.04, 0.22 + 0.1 * ((x / 9 + y / 7) % 3) as f32 / 3.0, 0.45] } } else { [0.925f32, 0.922, 0.918] };
    let sky = |x: u32, y: u32| if y > 120 { if x % 200 > 90 { [0.06, 0.2, 0.42 - 0.1 * ((x / 11 + y / 5) % 2) as f32] } else { let v = 0.62 + 0.16 * ((x / 7 + y / 9) % 4) as f32 / 4.0; [v, v * 0.97, v * 0.9] } } else { [0.973f32, 0.975, 0.975] };
    for (n, see) in [("STUDIO", &studio as &dyn Fn(u32, u32) -> [f32; 3]), ("SKY", &sky)] {
        let (c, out) = drawn(&d, n, see);
        let was = patch(&out(json!({"exposure": 0})), [0.1, 0.1]);
        let o = d.f.call("photo", json!({"op": "tone", "ids": [c]}));
        let now = patch(&out(json!({"hue": 0})), [0.1, 0.1]);
        println!("{n}: {was:.3?} -> {now:.3?} {}", o["toned"][0]["values"]);
        assert!(luma(now) > luma(was) - 0.02, "{n}: white {was:.3?} became {now:.3?}: {}", o["toned"][0]["values"]);
    }
}
/// One that was rejected among the chosen photos holds nothing up: it is developed as they are.
#[test]
fn automatic_tone_of_photos_of_which_one_is_rejected() {
    let d = Desk::jpegs("rejected", &[[0.2; 3], [0.1; 3], [0.15; 3]]);
    let l = d.f.call("photo", json!({"op": "list", "album": "A"}))["photos"].clone();
    let ids: Vec<Value> = l.as_array().unwrap().iter().map(|p| p["clip"].clone()).collect();
    d.f.call("photo", json!({"op": "tag", "ids": [ids[1]], "rating": -1}));
    let o = d.f.call("photo", json!({"op": "tone", "ids": ids}));
    let light: Vec<f64> = o["toned"].as_array().unwrap().iter().map(|t| t["values"]["exposure"].as_f64().unwrap()).collect();
    assert!(light.len() == 3 && light.iter().all(|v| *v > 0.2), "{o}");
}
/// A photo that has its contrast does not get grey by automatic tone: somebody in white before a dark wall.
#[test]
fn automatic_tone_leaves_contrast() {
    let d = Desk::jpegs("contrast", &[[1.0; 3]]);
    let (c, out) = drawn(&d, "SUIT", |x, y| {
        let n = ((x / 5 + y / 7) % 5) as f32 / 5.0;
        match (x, y) {
            (300..400, 80..) => [0.78 + 0.24 * n, 0.78 + 0.24 * n, 0.77 + 0.23 * n].map(|v: f32| v.min(0.985)),
            (320..380, 30..80) => [0.70, 0.50, 0.42],
            (0..150, _) => [0.45 * n, 0.12, 0.14],
            _ => [0.005 + 0.05 * n, 0.01 + 0.09 * n, 0.02 + 0.14 * n],
        }
    });
    let spread = |i: Image| { let v: Vec<f32> = i.px.iter().map(|p| luma([p[0], p[1], p[2]])).collect(); let m = v.iter().sum::<f32>() / v.len() as f32; (v.iter().map(|v| (v - m).powi(2)).sum::<f32>() / v.len() as f32).sqrt() };
    let was = spread(out(json!({"exposure": 0})));
    let o = d.f.call("photo", json!({"op": "tone", "ids": [c]}));
    let now = spread(out(json!({"hue": 0})));
    println!("{was:.3} -> {now:.3} {}", o["toned"][0]["values"]);
    assert!(now > was.min(0.27) * 0.98, "{was:.3} became {now:.3}: {}", o["toned"][0]["values"]);
}
/// What is fine in a photo of a drone has the contrast that its camera gives it; photos of other cameras, which give no more than this program, get none.
#[test]
#[ignore = "needs media/photos"]
fn what_is_fine_is_as_the_camera_showed_it() {
    let d = Desk::jpegs("fine", &[[1.0; 3]]);
    let photos = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/photos");
    for (file, some) in [("7823.dng", true), ("6885.nef", false), ("6404.cr3", false)] {
        let m = d.f.call("media_import", json!({"paths": [photos.join(file)]}))["imported"][0]["id"].clone();
        let c = d.f.call("photo", json!({"op": "album", "name": file, "ids": [m], "plain": true}))["added"][0]["clip"].clone();
        d.f.call("photo", json!({"op": "auto", "ids": [c]}));
        let p = d.f.app.project();
        let id: u64 = c.as_str().unwrap().strip_prefix("clip:").unwrap().parse().unwrap();
        let clip = p.sequences.values().find_map(|s| s.clip(id)).unwrap();
        let v: Vec<f32> = clip.grade.as_ref().unwrap().nodes.iter().map(|n| n.params.f(pn_model::schemas::node(), pn_model::schemas::np::MID_DETAIL, pn_base::Time::ZERO)).filter(|v| *v != 0.0).collect();
        println!("{file}: {v:?}");
        assert_eq!(v.len(), some as usize, "{file}: {v:?}");
        assert!(v.iter().all(|v| (20.0..=40.0).contains(v)), "{file}: {v:?}")
    }
}
