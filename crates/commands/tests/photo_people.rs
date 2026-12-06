//! People in a set of photos: one of them is the same one in all of it. (The people are drawn.)
mod cutting;
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use cutting::*;
use people::{Person, Place, portrait};
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::path::Path;

const W: u32 = 1200;
const H: u32 = 800;
const HEAD: f32 = 0.085;
struct Desk {
    f: Film,
    clips: Vec<String>,
}
/// A set of photos with people in them: who, and where their head is.
fn desk(name: &str, photos: &[&[(usize, f32)]]) -> Desk {
    let f = picture_film(&format!("people-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let ids: Vec<Value> = photos
        .iter()
        .enumerate()
        .map(|(i, v)| {
            let all: Vec<Place> = v.iter().map(|(who, x)| Place { who: Person::cast(*who), head: [*x, 0.3], size: HEAD }).collect();
            let px = portrait(W, H, &all, 1.0).bgra.as_chunks::<4>().0.iter().map(|c| [c[2], c[1], c[0], 255].map(|v| v as f32 / 255.0)).collect();
            let p = f.dir.join(format!("photo_{i}.png"));
            pn_media::save_image(&p, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
            f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone()
        })
        .collect();
    let o = f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let clips: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    f.call("grade_group", json!({"op": "add", "clips": clips, "name": "G", "timeline": "A"}));
    Desk { f, clips }
}
impl Desk {
    fn photo(&self, v: Value) -> Value {
        self.f.call("photo", v)
    }
    fn out(&self) -> Vec<Image> {
        let o = self.photo(json!({"op": "export", "album": "A", "folder": self.f.dir.join("out"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        o["photos"].as_array().unwrap().iter().map(|p| pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap()).collect()
    }
}
/// How much a place has changed.
fn moved(a: &Image, b: &Image, x: f32, y: f32) -> f32 {
    let at = |i: &Image| i.px[((y * i.h as f32) as u32 * i.w + (x * i.w as f32) as u32) as usize];
    let (p, q) = (at(a), at(b));
    (0..3).map(|k| (p[k] - q[k]).abs()).fold(0.0, f32::max)
}
/// The chest of somebody whose head is there.
const CHEST: f32 = 0.3 + HEAD * 2.8;

/// Two who change places, and one of them leaves: whoever was pressed is changed where he is, the other nowhere, and the photo without him not at all.
#[test]
fn one_person_is_the_same_in_every_photo_of_a_set() {
    let d = desk("same", &[&[(0, 0.27), (1, 0.73)], &[(0, 0.4), (1, 0.6)], &[(0, 0.66), (1, 0.3)], &[(1, 0.3)]]);
    let was = d.out();
    let o = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "person", "points": [[0.27, CHEST]], "values": {"exposure": 1.0}}));
    let now = d.out();
    let of = |i: usize, x: f32| moved(&was[i], &now[i], x, CHEST);
    for (i, (he, other)) in [(0.27, 0.73), (0.4, 0.6), (0.66, 0.3)].into_iter().enumerate() {
        assert!(of(i, he) > 0.08, "photo {i}: he was not changed ({}): {o}", of(i, he));
        assert!(of(i, other) < 0.02, "photo {i}: the other was changed ({}): {o}", of(i, other))
    }
    assert!(of(3, 0.3) < 0.02, "he is not in the last one: {o}");
    // and that is said
    let told = d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["masks"][0].clone();
    assert_eq!((&told["found_in"], &told["not_in"]), (&json!(3), &json!([d.clips[3]])), "{told}");
    // whichever photo is pressed, it is the same one
    let o = d.photo(json!({"op": "mask", "ids": [d.clips[2]], "part": "person", "points": [[0.66, CHEST]], "values": {"exposure": -1.0}}));
    let again = d.out();
    assert!(moved(&now[0], &again[0], 0.27, CHEST) > 0.08 && moved(&now[0], &again[0], 0.73, CHEST) < 0.02, "{o}")
}
/// They are found in a photo that joins the set later, in one that the mask is pasted onto, in a second copy and in one that is turned on its side.
#[test]
fn who_is_meant_goes_where_the_mask_goes() {
    let d = desk("later", &[&[(0, 0.27), (1, 0.73)], &[(0, 0.4), (1, 0.6)], &[(0, 0.66), (1, 0.3)], &[(1, 0.4), (0, 0.8)]]);
    for c in &d.clips[2..] {
        d.f.call("grade_group", json!({"op": "remove", "clips": [c], "timeline": "A"}));
    }
    let was = d.out();
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "person", "points": [[0.27, CHEST]], "values": {"exposure": 1.0}}));
    assert!(moved(&was[2], &d.out()[2], 0.66, CHEST) < 0.002);
    let g = d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["group"]["group"].as_str().expect("a set").to_string();
    d.f.call("grade_group", json!({"op": "add", "clips": [d.clips[2]], "group": g, "timeline": "A"}));
    d.photo(json!({"op": "paste", "from": d.clips[0], "ids": [d.clips[3]], "what": ["masks"]}));
    let now = d.out();
    for (i, he, other) in [(0, 0.27, 0.73), (2, 0.66, 0.3), (3, 0.8, 0.4)] {
        let (a, b) = (moved(&was[i], &now[i], he, CHEST), moved(&was[i], &now[i], other, CHEST));
        assert!(a > 0.08 && b < 0.02, "photo {i}: {a} {b}");
    }
    d.photo(json!({"op": "duplicate", "ids": [d.clips[0]]}));
    d.photo(json!({"op": "edit", "ids": [d.clips[3]], "values": {"turn": 180}}));
    let then = d.out();
    assert!(moved(&then[1], &now[0], 0.27, CHEST) < 0.01, "a second copy");
    assert!(moved(&was[3], &turned(&then[4]), 0.8, CHEST) > 0.08 && moved(&was[3], &turned(&then[4]), 0.4, CHEST) < 0.02, "turned");
}
/// The other way up.
fn turned(i: &Image) -> Image {
    Image { px: i.px.iter().rev().copied().collect(), ..i.clone() }
}
/// So are their face and clothes: a place on somebody says whose is meant.
#[test]
fn the_face_of_one_person_goes_along() {
    let d = desk("face", &[&[(0, 0.27), (1, 0.73)], &[(0, 0.66), (1, 0.3)]]);
    let was = d.out();
    let o = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "face_skin", "points": [[0.27, CHEST]], "values": {"exposure": -1.5}}));
    let now = d.out();
    // the cheek beside the nose
    let cheek = |i: usize, x: f32| [-0.3f32, 0.3].map(|k| moved(&was[i], &now[i], x + k * HEAD * H as f32 / W as f32, 0.3 + HEAD * 0.25)).into_iter().fold(0.0, f32::max);
    for (i, (he, other)) in [(0.27, 0.73), (0.66, 0.3)].into_iter().enumerate() {
        assert!(cheek(i, he) > 0.08 && cheek(i, other) < 0.02, "photo {i}: {} and {}: {o}", cheek(i, he), cheek(i, other))
    }
}
/// Where nobody is, nothing is made.
#[test]
fn a_place_without_anybody_is_refused() {
    let d = desk("nobody", &[&[(0, 0.27)], &[(0, 0.4)]]);
    let e = d.f.no("photo", json!({"op": "mask", "ids": [d.clips[0]], "part": "person", "points": [[0.9, 0.1]]}));
    assert!(e.contains("nobody was recognised there"), "{e}");
    assert!(d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["masks"].as_array().is_none_or(|m| m.is_empty()))
}
/// Automatic tone lightens a dark photo, but never so far that a face burns out.
#[test]
fn tone_keeps_the_drawing_of_skin() {
    let f = picture_film("people-tone", 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let head = [0.5f32, 0.4];
    let size = 0.2;
    // a pale face in the light, in front of what is nearly dark
    let all = portrait(W, H, &[Place { who: Person::cast(1), head, size }], 1.0);
    let px = all.bgra.as_chunks::<4>().0.iter().enumerate().map(|(i, c)| {
        let (x, y) = ((i as u32 % W) as f32 / W as f32, (i as u32 / W) as f32 / H as f32);
        let near = ((x - head[0]) * W as f32 / H as f32).hypot(y - head[1]) < size * 1.25;
        let k = if near { 0.7 } else { 0.1 };
        [c[2] as f32 / 255.0 * k, c[1] as f32 / 255.0 * k, c[0] as f32 / 255.0 * k, 1.0]
    });
    let p = f.dir.join("photo.png");
    pn_media::save_image(&p, &Image { w: W, h: H, px: px.collect(), color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
    let id = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let o = f.call("photo", json!({"op": "album", "name": "T", "ids": [id]}));
    // share of the middle of the face that is burnt out, and how light it is
    let face = |name: &str| {
        let out = f.call("photo", json!({"op": "export", "album": "T", "folder": f.dir.join(name), "format": "png", "space": "srgb", "metadata": "none"}));
        let i = pn_media::load_image(Path::new(out["photos"][0]["path"].as_str().unwrap())).unwrap();
        let (mut all, mut burnt, mut light) = (0.0f32, 0.0f32, 0.0f32);
        for (k, p) in i.px.iter().enumerate() {
            let (x, y) = ((k as u32 % i.w) as f32 / i.w as f32, (k as u32 / i.w) as f32 / i.h as f32);
            if ((x - head[0]) * i.w as f32 / i.h as f32).hypot(y - head[1]) < size * 0.55 {
                (all, light) = (all + 1.0, light + p[1]);
                burnt += (p[0].max(p[1]).max(p[2]) > 0.985) as u8 as f32
            }
        }
        (burnt / all, light / all)
    };
    let was = face("before");
    let t = f.call("photo", json!({"op": "tone", "album": "T"}));
    let now = face("after");
    println!("{was:?} {now:?} {}", t["toned"][0]["values"]);
    let _ = o;
    assert!(now.1 > was.1 - 0.02 && now.0 < was.0 + 0.03, "{was:?} became {now:?}: {t}")
}
