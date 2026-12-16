//! The crop of an aspect placed by what is in the photo (`compose`): an upright crop of a wide photo goes where the person is, with the face a third from its
//! top, and cuts no face in two; without compose it lies in the middle. (The people are drawn.)
mod cutting;
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use cutting::*;
use people::{Person, Place, portrait};
use pn_media::{Image, ImageFormat};
use serde_json::json;

const W: u32 = 1200;
const H: u32 = 800;
const HEAD: f32 = 0.085;
/// An album of one photo with people whose heads are at these places across it.
fn album(name: &str, heads: &[f32]) -> (Film, String) {
    let f = picture_film(&format!("compose-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let all: Vec<Place> = heads.iter().enumerate().map(|(i, x)| Place { who: Person::cast(i), head: [*x, 0.3], size: HEAD }).collect();
    let px = portrait(W, H, &all, 1.0).bgra.as_chunks::<4>().0.iter().map(|c| [c[2], c[1], c[0], 255].map(|v| v as f32 / 255.0)).collect();
    let p = f.dir.join("photo.png");
    pn_media::save_image(&p, &Image { w: W, h: H, px, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
    let m = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let o = f.call("photo", json!({"op": "album", "name": "A", "ids": [m]}));
    let clip = o["added"][0]["clip"].as_str().unwrap().to_string();
    (f, clip)
}
fn crop(f: &Film, clip: &str) -> [f64; 4] {
    let o = f.call("photo", json!({"op": "get", "ids": [clip]}));
    let v: Vec<f64> = o["photos"][0]["crop"].as_array().unwrap().iter().map(|x| x.as_f64().unwrap()).collect();
    v.try_into().unwrap()
}
#[test]
fn an_upright_crop_goes_where_somebody_is() {
    let (f, clip) = album("one", &[0.2]);
    f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"aspect": "9:16"}}));
    let middle = crop(&f, &clip);
    assert!((middle[0] + middle[2] * 0.5 - 0.5).abs() < 0.01, "without compose it lies in the middle: {middle:?}");
    f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"aspect": "9:16", "compose": true}}));
    let r = crop(&f, &clip);
    assert!((r[2] - middle[2]).abs() < 1e-3 && (r[3] - middle[3]).abs() < 1e-3, "as large as it was: {r:?} {middle:?}");
    // the head (0.2 ± half its size) is inside, a third or so from the left or in the middle
    assert!(r[0] < 0.2 - HEAD as f64 && r[0] + r[2] > 0.2 + HEAD as f64, "{r:?}");
}
/// Of two people, where the square in the middle cuts a face in two, the composed square cuts none and has somebody in it.
#[test]
fn of_two_no_face_is_cut() {
    let (f, clip) = album("two", &[0.2, 0.45]);
    let whole = |r: [f64; 4], x: f64| r[0] <= x - HEAD as f64 * 0.75 && r[0] + r[2] >= x + HEAD as f64 * 0.75;
    let out = |r: [f64; 4], x: f64| r[0] >= x + HEAD as f64 * 0.75 || r[0] + r[2] <= x - HEAD as f64 * 0.75;
    f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"aspect": "1:1"}}));
    let middle = crop(&f, &clip);
    assert!(!whole(middle, 0.2) && !out(middle, 0.2), "the square in the middle cuts the face at 0.2: {middle:?}");
    f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"aspect": "1:1", "compose": true}}));
    let r = crop(&f, &clip);
    for x in [0.2, 0.45] {
        assert!(whole(r, x) || out(r, x), "the face at {x} is cut: {r:?}");
    }
    assert!(whole(r, 0.2) || whole(r, 0.45), "nobody is in it: {r:?}");
}
#[test]
fn compose_asks_for_an_aspect() {
    let (f, clip) = album("alone", &[0.5]);
    let e = f.no("photo", json!({"op": "edit", "ids": [clip], "values": {"compose": true}}));
    assert!(e.contains("name the aspect"), "{e}");
}
/// A photo that is not cropped gets a crop of its own shape, four fifths as large across, around the person in it.
#[test]
fn a_whole_photo_comes_closer_around_somebody() {
    let (f, clip) = album("whole", &[0.25]);
    f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"aspect": "original", "compose": true}}));
    let r = crop(&f, &clip);
    assert!((r[2] - 0.8).abs() < 1e-3 && (r[3] - 0.8).abs() < 1e-3, "{r:?}");
    assert!(r[0] < 0.25 - HEAD as f64 && r[0] + r[2] > 0.25 + HEAD as f64 && r[0] < 0.1, "it went towards the person: {r:?}");
}
/// Of a photo in which nothing stands out Compose leaves the crop as it is, and says so.
#[test]
fn where_nothing_stands_out_nothing_moves() {
    let f = picture_film("compose-empty", 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let p = f.dir.join("grey.png");
    pn_media::save_image(&p, &Image { w: W, h: H, px: vec![[0.5, 0.5, 0.5, 1.0]; (W * H) as usize], color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
    let m = f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let clip = f.call("photo", json!({"op": "album", "name": "A", "ids": [m]}))["added"][0]["clip"].as_str().unwrap().to_string();
    let o = f.call("photo", json!({"op": "edit", "ids": [clip], "values": {"aspect": "original", "compose": true}}));
    let r = crop(&f, &clip);
    assert!((r[2] - 1.0).abs() < 1e-6 && (r[3] - 1.0).abs() < 1e-6, "{r:?}");
    assert_eq!(o["nothing_stands_out"], json!([clip]), "{o}");
}
