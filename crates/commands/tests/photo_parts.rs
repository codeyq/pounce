//! Parts of a photo that are changed by themselves, alone and in a set, and what is repaired in it.
mod cutting;
#[path = "../../vision/tests/common/people.rs"]
#[allow(dead_code)]
mod people;
use cutting::*;
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::path::Path;

const W: usize = 600;
const H: usize = 400;
struct Desk {
    f: Film,
    clips: Vec<String>,
}
type Px = dyn Fn(usize, f32, f32) -> [f32; 3];
/// An album of photos that are drawn: number, x and y in shares.
fn desk(name: &str, n: usize, px: &Px) -> Desk {
    let f = picture_film(&format!("parts-{name}"), 1, (16, 16), (64, 64), |_, _, _| [0.0; 3]);
    let ids: Vec<Value> = (0..n)
        .map(|i| {
            let v = (0..W * H).map(|k| px(i, ((k % W) as f32 + 0.5) / W as f32, ((k / W) as f32 + 0.5) / H as f32)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
            let p = f.dir.join(format!("photo_{i}.png"));
            pn_media::save_image(&p, &Image { w: W as u32, h: H as u32, px: v, color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
            f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone()
        })
        .collect();
    let o = f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let clips = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    Desk { f, clips }
}
impl Desk {
    fn photo(&self, v: Value) -> Value {
        self.f.call("photo", v)
    }
    /// All photos are one set.
    fn set(&self) {
        self.f.call("grade_group", json!({"op": "add", "clips": self.clips, "name": "G", "timeline": "A"}));
    }
    fn out(&self) -> Vec<Image> {
        let o = self.photo(json!({"op": "export", "album": "A", "folder": self.f.dir.join("out"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true}));
        o["photos"].as_array().unwrap().iter().map(|p| pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap()).collect()
    }
}
fn at(i: &Image, x: f32, y: f32) -> [f32; 3] {
    let p = i.px[((y * i.h as f32) as u32 * i.w + (x * i.w as f32) as u32) as usize];
    [p[0], p[1], p[2]]
}
/// How far a place has changed, against how far all of it does: 0 nothing, 1 as much.
fn share(was: &Image, all: &Image, now: &Image, x: f32, y: f32) -> f32 {
    let (a, b, c) = (at(was, x, y)[1], at(all, x, y)[1], at(now, x, y)[1]);
    (c - a) / (b - a)
}
/// The largest difference of two pictures. (What has an effect goes through a picture of half floats: a step of its last bits is none.)
fn apart(a: &Image, b: &Image) -> f32 {
    a.px.iter().zip(&b.px).flat_map(|(a, b)| [0, 1, 2].map(|k| (a[k] - b[k]).abs())).fold(0.0, f32::max)
}
const GREY: &Px = &|_, _, _| [0.4; 3];
const UP: f32 = 0.7;
/// A photo without anything, and with all of it changed as the masks of these tests change it.
fn ends(d: &Desk) -> (Image, Image) {
    let was = d.out().swap_remove(0);
    d.photo(json!({"op": "edit", "ids": [d.clips[0]], "alone": true, "values": {"exposure": UP}}));
    let all = d.out().swap_remove(0);
    d.photo(json!({"op": "edit", "ids": [d.clips[0]], "alone": true, "values": {"exposure": 0}}));
    (was, all)
}
#[track_caller]
fn near(a: f32, b: f32, what: &str) {
    assert!((a - b).abs() < 0.04, "{what}: {a}, not {b}")
}
#[test]
fn gradients_ellipses_and_strokes_lie_where_they_are_said() {
    let d = desk("drawn", 1, GREY);
    let (was, all) = ends(&d);
    let mask = |v: Value| {
        let mut a = json!({"op": "mask", "ids": [d.clips[0]], "values": {"exposure": UP}});
        a.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        d.photo(a)
    };
    // from where it is whole to where it ends, whichever way it lies
    for (a, b) in [([0.5, 0.2], [0.5, 0.8]), ([0.8, 0.5], [0.2, 0.5]), ([0.3, 0.3], [0.6, 0.7])] {
        let m = mask(json!({"part": "linear", "points": [a, b]}));
        let now = d.out().swap_remove(0);
        let s = |k: f32| share(&was, &all, &now, a[0] + (b[0] - a[0]) * k, a[1] + (b[1] - a[1]) * k);
        near(s(0.01), 1.0, "where it is whole");
        near(s(0.5), 0.5, "in its middle");
        near(s(0.99), 0.0, "where it ends");
        d.f.undo();
        assert!(m["mask"].as_str().unwrap().starts_with("node:"));
        assert!(apart(&d.out().swap_remove(0), &was) < 2e-3, "one step takes it back")
    }
    let m = mask(json!({"part": "radial", "points": [[0.5, 0.5], [0.7, 0.8]], "soft": 0.1}));
    let now = d.out().swap_remove(0);
    near(share(&was, &all, &now, 0.5, 0.5), 1.0, "the middle of an ellipse");
    near(share(&was, &all, &now, 0.65, 0.5), 1.0, "its side");
    near(share(&was, &all, &now, 0.72, 0.5), 0.0, "beside it");
    near(share(&was, &all, &now, 0.68, 0.77), 0.0, "the corner of the box around it");
    // a brush takes away from it
    let m = m["mask"].as_str().unwrap();
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "mask": m, "part": "brush", "join": "subtract", "points": [[0.4, 0.5], [0.5, 0.5]], "radius": 0.05, "soft": 0}));
    let now = d.out().swap_remove(0);
    near(share(&was, &all, &now, 0.45, 0.5), 0.0, "painted out");
    near(share(&was, &all, &now, 0.45, 0.6), 1.0, "beside the stroke");
    // half of it
    d.photo(json!({"op": "mask", "mask": m, "ids": [d.clips[0]], "amount": 50}));
    let now = d.out().swap_remove(0);
    let half = share(&was, &all, &now, 0.45, 0.6);
    assert!((0.35..0.65).contains(&half), "{half}");
    let told = d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["masks"].clone();
    assert_eq!((told.as_array().unwrap().len(), &told[0]["amount"], &told[0]["of"]), (1, &json!(50.0), &json!("photo")), "{told}");
    let what: Vec<(&Value, &Value)> = told[0]["parts"].as_array().unwrap().iter().map(|p| (&p["part"], &p["join"])).collect();
    assert_eq!(what, [(&json!("radial"), &json!("add")), (&json!("brush"), &json!("subtract"))]);
}
#[test]
fn parts_are_added_taken_out_and_crossed() {
    let d = desk("joined", 1, GREY);
    let (was, all) = ends(&d);
    let left = json!([[0.35, 0.5], [0.55, 0.8]]);
    let right = json!([[0.65, 0.5], [0.85, 0.8]]);
    // (place, both, the first without the second, only where both are)
    let want = [(0.25, [1.0, 1.0, 0.0]), (0.5, [1.0, 0.0, 1.0]), (0.75, [1.0, 0.0, 0.0]), (0.95, [0.0; 3])];
    for (i, join) in ["add", "subtract", "intersect"].into_iter().enumerate() {
        let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "radial", "points": left, "soft": 0.05, "values": {"exposure": UP}}));
        d.photo(json!({"op": "mask", "ids": [d.clips[0]], "mask": m["mask"], "part": "radial", "points": right, "soft": 0.05, "join": join}));
        let now = d.out().swap_remove(0);
        for (x, k) in want {
            near(share(&was, &all, &now, x, 0.5), k[i], &format!("{join} at {x}"))
        }
        d.f.call("grade_node", json!({"op": "remove", "node": m["mask"], "timeline": "A"}));
    }
}
#[test]
fn colours_and_light_make_a_part() {
    // green below, blue above, bright to the right
    let d = desk("range", 1, &|_, x, y| { let k = 0.25 + 0.6 * x; if y > 0.5 { [0.3 * k, k, 0.3 * k] } else { [0.3 * k, 0.4 * k, k] } });
    let (was, all) = ends(&d);
    let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "color", "points": [[0.5, 0.75]], "values": {"exposure": UP}}));
    let now = d.out().swap_remove(0);
    near(share(&was, &all, &now, 0.5, 0.75), 1.0, "the colour that was shown");
    near(share(&was, &all, &now, 0.3, 0.9), 1.0, "the same in less light");
    near(share(&was, &all, &now, 0.5, 0.25), 0.0, "another colour");
    // narrowed by what is drawn
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "mask": m["mask"], "part": "radial", "points": [[0.5, 0.5], [0.7, 0.9]], "soft": 0.05}));
    let now = d.out().swap_remove(0);
    near(share(&was, &all, &now, 0.5, 0.75), 1.0, "that colour in the ellipse");
    near(share(&was, &all, &now, 0.9, 0.75), 0.0, "that colour beside it");
    d.f.call("grade_node", json!({"op": "remove", "node": m["mask"], "timeline": "A"}));
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "light", "tones": [0.0, 0.3], "soft": 0.1, "values": {"exposure": UP}}));
    let now = d.out().swap_remove(0);
    near(share(&was, &all, &now, 0.02, 0.25), 1.0, "what is dark");
    near(share(&was, &all, &now, 0.95, 0.75), 0.0, "what is bright");
    let e = d.f.no("photo", json!({"op": "mask", "ids": [d.clips[0]], "mask": m["mask"], "part": "light"}));
    assert!(e.contains("node"), "{e}");
}
/// How light a colour of sRGB looks.
fn light(c: [f32; 3]) -> f32 {
    pn_render::keyed::Keyed::light(c)
}
/// A part by its light goes by what is seen of the photo: black is 0, white is 1, blue is as light as it looks, and grain makes no edge.
#[test]
fn a_part_by_its_light_is_what_is_seen() {
    // above greys from black to white, below a blue sky with grain that gets lighter to the right
    let grain = |x: f32, y: f32| (((x * 12.9898 * 600.0 + y * 78.233 * 400.0).sin() * 43758.547).fract() - 0.5) * 0.05;
    let d = desk("seen", 1, &move |_, x, y| if y < 0.5 { [x; 3] } else { let k = 0.6 + 0.5 * x + grain(x, y); [0.16 * k, 0.36 * k, 0.88 * k].map(|v| v.clamp(0.0, 1.0)) });
    let was = d.out().swap_remove(0);
    let taken = |tones: [f32; 2]| -> Image {
        let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "light", "tones": tones, "soft": 0, "values": {"exposure": -3}}));
        let now = d.out().swap_remove(0);
        d.f.call("grade_node", json!({"op": "remove", "node": m["mask"], "timeline": "A"}));
        now
    };
    let is_in = |now: &Image, x: f32, y: f32| at(now, x, y)[2] < 0.88 * at(&was, x, y)[2];
    for from in [0.25, 0.5, 0.75, 0.95] {
        let now = taken([from, 1.0]);
        for i in 0..100 {
            let x = (i as f32 + 0.5) / 100.0;
            let l = light(at(&was, x, 0.25));
            if l > 0.05 && (l - from).abs() > 0.03 {
                assert_eq!(is_in(&now, x, 0.25), l > from, "from {from} on: a grey of {:?}, which is {l:.2}", at(&was, x, 0.25))
            }
        }
        assert!(is_in(&now, 0.999, 0.25), "from {from} on: white");
    }
    // the lightest white alone, and nothing that is darker than it
    let now = taken([0.99, 1.0]);
    assert!(is_in(&now, 0.999, 0.25) && !is_in(&now, 0.9, 0.25));
    // a sky that is as light as a grey of 0.4 is in with it; its edge lies where it is as light, without dots
    let mid = |x: f32| light([0, 1, 2].map(|k| (0..40).map(|i| at(&was, x, 0.55 + 0.01 * i as f32)[k]).sum::<f32>() / 40.0));
    let from = (mid(0.5) * 100.0).round() / 100.0;
    assert!(from > 0.4, "{from}: blue is darker than it looks");
    let now = taken([from, 1.0]);
    let mut dots = 0;
    for y in 230..390 {
        let row: Vec<bool> = (4..W - 4).map(|x| is_in(&now, (x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32)).collect();
        dots += row.windows(2).filter(|p| p[0] != p[1]).count();
        assert!(!row[60] && row[W - 80], "row {y}");
    }
    println!("{:.1} borders in a row", dots as f32 / 160.0);
    assert!(dots < 4 * 160, "{dots} borders in 160 rows");
}
/// A limit of a photo of before goes by what it went by, also when it is changed; one of film does, always.
#[test]
fn limits_of_before_stay() {
    let d = desk("before", 1, &|_, x, _| [x; 3]);
    let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "light", "tones": [0.6, 1.0], "soft": 0, "values": {"exposure": -3}}));
    let seen = || -> bool {
        let (p, s) = (d.f.app.project(), pn_model::schemas::node());
        let (owner, node) = m["mask"].as_str().unwrap().trim_start_matches("node:").split_once('/').map(|(a, b)| (a.parse().unwrap(), b.parse().unwrap())).unwrap();
        let clip = p.sequences.values().find_map(|s| s.clip(owner).cloned()).unwrap();
        clip.grade.as_ref().unwrap().node(node).unwrap().params.b(s, pn_model::schemas::np::QUAL_SEEN, pn_base::Time::ZERO)
    };
    assert!(seen(), "a new one goes by what is seen");
    // (as it is in a file of then)
    d.f.call("param_set", json!({"target": m["mask"], "timeline": "A", "values": {"qual_seen": false}}));
    let was = d.out().swap_remove(0);
    d.f.call("param_set", json!({"target": m["mask"], "timeline": "A", "values": {"qual_lum": [0.5, 1.0, 0.0, 0.0]}}));
    assert!(!seen(), "it is changed, and goes by something else");
    d.f.call("param_set", json!({"target": m["mask"], "timeline": "A", "values": {"qual_lum": [0.6, 1.0, 0.0, 0.0]}}));
    assert!(apart(&was, &d.out().swap_remove(0)) < 1e-4);
    // white was 0.953 there: from 0.97 on there was nothing
    d.f.call("param_set", json!({"target": m["mask"], "timeline": "A", "values": {"qual_lum": [0.97, 1.0, 0.0, 0.0]}}));
    assert!(at(&d.out().swap_remove(0), 0.999, 0.5)[0] > 0.98);
}
/// A range of colour is of the colours that were picked: more of them come and go, and it is wider and softer as it is said. What `get` tells can be said again.
#[test]
fn a_range_of_colour_is_changed_later() {
    // orange, what is a little yellower, blue, green; darker to the bottom
    const COLOURS: [[f32; 3]; 4] = [[0.85, 0.5, 0.2], [0.85, 0.6, 0.2], [0.25, 0.4, 0.85], [0.3, 0.7, 0.3]];
    let d = desk("picked", 1, &|_, x, y| COLOURS[((x * 4.0) as usize).min(3)].map(|v| v * (1.0 - 0.5 * y)));
    let (was, all) = ends(&d);
    let id = d.clips[0].clone();
    let m = d.photo(json!({"op": "mask", "ids": [id], "part": "color", "points": [[0.12, 0.3]], "values": {"exposure": UP}, "name": "Warm"}))["mask"].clone();
    let change = |v: Value| {
        let mut a = json!({"op": "mask", "ids": [id], "mask": m, "part": "color"});
        a.as_object_mut().unwrap().extend(v.as_object().unwrap().clone());
        d.photo(a);
    };
    let of = |x: f32, y: f32| share(&was, &all, &d.out().swap_remove(0), x, y);
    let told = || d.photo(json!({"op": "get", "ids": [id]}))["photos"][0]["masks"][0].clone();
    near(of(0.12, 0.3), 1.0, "what was picked");
    near(of(0.12, 0.9), 1.0, "the same in the shade");
    near(of(0.62, 0.3), 0.0, "blue");
    let t = told();
    assert!(t["name"] == "Warm" && t["parts"][0]["part"] == "color" && t["parts"][0]["width"] == 30.0 && t["parts"][0]["picks"].as_array().unwrap().len() == 1, "{t}");
    // wider and narrower: what is beside it
    change(json!({"width": 5, "soft": 0}));
    near(of(0.12, 0.3), 1.0, "what was picked, narrow");
    near(of(0.37, 0.3), 0.0, "what is beside it, narrow");
    change(json!({"width": 100}));
    near(of(0.37, 0.3), 1.0, "what is beside it, wide");
    change(json!({"width": 5, "soft": 1}));
    let half = of(0.37, 0.3);
    assert!((0.05..0.98).contains(&half), "soft: {half}");
    change(json!({"width": 30, "soft": 0.2}));
    // another colour comes, the first one goes
    change(json!({"join": "add", "points": [[0.62, 0.3]]}));
    near(of(0.12, 0.3), 1.0, "orange is in it still");
    near(of(0.62, 0.3), 1.0, "and blue");
    near(of(0.87, 0.3), 0.0, "green is not");
    assert_eq!(told()["parts"][0]["picks"].as_array().unwrap().len(), 2);
    change(json!({"pick": 1, "remove_it": true}));
    near(of(0.12, 0.3), 0.0, "orange is taken out");
    near(of(0.62, 0.3), 1.0, "blue stays");
    let e = d.f.no("photo", json!({"op": "mask", "ids": [id], "mask": m, "part": "color", "pick": 1, "remove_it": true}));
    assert!(e.contains("only colour"), "{e}");
    d.f.undo();
    near(of(0.12, 0.3), 1.0, "one step takes it back");
    // another one in their place
    change(json!({"points": [[0.87, 0.3]]}));
    near(of(0.87, 0.3), 1.0, "green instead");
    near(of(0.62, 0.3), 0.0, "no blue");
    // as a piece of another mask it is taken out of it, and stays so when it is changed
    let l = d.photo(json!({"op": "mask", "ids": [id], "part": "linear", "points": [[0.5, 0.95], [0.5, 1.0]], "values": {"exposure": UP}}))["mask"].clone();
    d.f.call("grade_node", json!({"op": "remove", "node": m, "timeline": "A"}));
    d.photo(json!({"op": "mask", "ids": [id], "mask": l, "part": "color", "join": "subtract", "points": [[0.87, 0.3]]}));
    d.photo(json!({"op": "mask", "ids": [id], "mask": l, "part": "color", "width": 40}));
    near(of(0.87, 0.3), 0.0, "green is out of the gradient");
    near(of(0.12, 0.3), 1.0, "the rest of it is in");
    let t = told();
    assert!(t["parts"][1]["join"] == "subtract" && t["parts"][1]["width"] == 40.0, "{t}");
}
/// A range of light: both its ends and how far it fades out beyond them.
#[test]
fn a_range_of_light_is_changed_later() {
    let d = desk("tones", 1, &|_, x, _| [x; 3]);
    let (was, all) = ends(&d);
    let id = d.clips[0].clone();
    let m = d.photo(json!({"op": "mask", "ids": [id], "part": "light", "values": {"exposure": UP}}))["mask"].clone();
    let tones = || d.photo(json!({"op": "get", "ids": [id]}))["photos"][0]["masks"][0]["parts"][0]["tones"].clone();
    assert_eq!(tones(), json!([0.5, 1.0, 0.1, 0.1]));
    for t in [json!([0.3, 0.6, 0.0, 0.25]), json!([0.2, 0.4, 0.15, 0.0])] {
        d.photo(json!({"op": "mask", "ids": [id], "mask": m, "part": "light", "tones": t}));
        assert_eq!(tones(), t);
    }
    // (what is not said stays)
    d.photo(json!({"op": "mask", "ids": [id], "mask": m, "part": "light", "tones": [0.4, 0.7]}));
    assert_eq!(tones(), json!([0.4, 0.7, 0.15, 0.0]));
    d.photo(json!({"op": "mask", "ids": [id], "mask": m, "part": "light", "soft": 0}));
    assert_eq!(tones(), json!([0.4, 0.7, 0.0, 0.0]));
    let now = d.out().swap_remove(0);
    let is_in = |x: f32| share(&was, &all, &now, x, 0.5) > 0.5;
    assert!(is_in(0.5) && !is_in(0.1) && !is_in(0.95));
}
/// What is drawn lies in every photo of a set, what is painted is of one.
#[test]
fn a_set_and_one_of_its_photos() {
    let d = desk("set", 3, GREY);
    let (was, all) = ends(&d);
    d.set();
    let ball = json!([[0.3, 0.5], [0.4, 0.65]]);
    let m = d.photo(json!({"op": "mask", "ids": [d.clips[1]], "part": "radial", "points": ball, "soft": 0.05, "values": {"exposure": UP}}));
    assert!(m["masks"][0]["photos"] == 3, "{m}");
    let changed = |x: f32| -> Vec<bool> { d.out().iter().map(|i| share(&was, &all, i, x, 0.5) > 0.9).collect() };
    assert_eq!(changed(0.3), [true; 3], "an ellipse of a set is in all of its photos");
    // a brush: of the photo alone, though it is in the set
    let b = d.photo(json!({"op": "mask", "ids": [d.clips[1]], "part": "brush", "points": [[0.7, 0.5]], "radius": 0.06, "soft": 0, "values": {"exposure": UP}}));
    assert_eq!(changed(0.7), [false, true, false], "{b}");
    assert!(b["mask"].as_str().unwrap().starts_with(&format!("node:{}/", d.clips[1].trim_start_matches("clip:"))), "{b}");
    // strokes over the mask of the set are in the photo that they were painted in
    d.photo(json!({"op": "mask", "ids": [d.clips[2]], "mask": m["mask"], "part": "brush", "points": [[0.9, 0.5]], "radius": 0.06, "soft": 0}));
    assert_eq!(changed(0.9), [false, false, true], "a stroke over the mask of a set");
    assert_eq!(changed(0.3), [true; 3]);
    // alone: one photo
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "radial", "alone": true, "points": [[0.5, 0.5], [0.55, 0.6]], "soft": 0.05, "values": {"exposure": UP}}));
    assert_eq!(changed(0.5), [true, false, false], "alone");
    let of = |k: usize| d.photo(json!({"op": "get", "ids": [d.clips[k]]}))["photos"][0]["masks"].as_array().unwrap().iter().map(|m| m["of"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!([of(0), of(1), of(2)], [vec!["photo", "set"], vec!["photo", "set"], vec!["set"]]);
}
#[test]
fn what_cannot_be_is_said() {
    let d = desk("said", 1, GREY);
    let no = |v: Value| { let mut a = json!({"op": "mask", "ids": [d.clips[0]]}); a.as_object_mut().unwrap().extend(v.as_object().unwrap().clone()); d.f.no("photo", a) };
    for (v, says) in [
        (json!({"part": "sky"}), "no sky was found"),
        (json!({"part": "water"}), "no water was found"),
        (json!({"part": "mountains"}), "no mountains were found"),
        (json!({"part": "people"}), "nobody was recognised"),
        (json!({"part": "lips"}), "no face"),
        (json!({"part": "hair"}), "no hair was found"),
        (json!({"part": "person"}), "where the person is"),
        (json!({"part": "color"}), "where the colour is seen"),
        (json!({"part": "brush"}), "the stroke"),
        (json!({"part": "linear", "points": [[0.5, 0.5]]}), "a gradient has two"),
        (json!({"part": "light", "tones": [0.5, 0.2]}), "darkest, brightest"),
        (json!({"part": "radial", "values": {"exposur": 1}}), "exposure"),
        (json!({}), "part:"),
    ] {
        let e = no(v.clone());
        assert!(e.contains(says), "{v}: {e}")
    }
    let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "radial"}));
    let e = no(json!({"part": "light", "mask": m["mask"], "join": "add"}));
    assert!(e.contains("another mask adds"), "{e}");
}

// ------------------------------------------------------------------ repairs
/// Stripes that lean, on light that falls off: whoever lays something wrong over them is seen.
fn ground(x: f32, y: f32) -> [f32; 3] {
    let s = ((x * 1.5 + y * 0.5) * 60.0).sin() * 0.06;
    let k = 0.35 + 0.25 * x + 0.1 * y;
    [k + s, k * 0.95 + s, k * 0.8 + s * 0.5]
}
fn in_spot(x: f32, y: f32, c: [f32; 2], r: f32) -> bool {
    ((x - c[0]) * 1.5).hypot(y - c[1]) < r
}
/// How far a part of a picture is from what it should be: mean over a disc.
fn off(i: &Image, truth: &dyn Fn(f32, f32) -> [f32; 3], c: [f32; 2], r: f32) -> f32 {
    let (mut s, mut n) = (0.0, 0.0);
    for k in 0..i.px.len() {
        let (x, y) = (((k as u32 % i.w) as f32 + 0.5) / i.w as f32, ((k as u32 / i.w) as f32 + 0.5) / i.h as f32);
        if in_spot(x, y, c, r) {
            let t = truth(x, y);
            s += (0..3).map(|k2| (i.px[k][k2] - t[k2]).abs()).sum::<f32>() / 3.0;
            n += 1.0
        }
    }
    s / n
}
#[test]
fn a_spot_is_healed_cloned_and_taken_back() {
    let (c, r) = ([0.6, 0.4], 0.03);
    let d = desk("heal", 1, &|_, x, y| if in_spot(x, y, [0.6, 0.4], 0.03) { [0.05, 0.02, 0.02] } else { ground(x, y) });
    let was = d.out().swap_remove(0);
    let before = off(&was, &ground, c, r * 0.9);
    assert!(before > 0.4, "{before}");
    let o = d.photo(json!({"op": "repair", "ids": [d.clips[0]], "how": "heal", "points": [c], "radius": r * 1.2, "soft": 0.1}));
    assert_eq!(o["places"], 1);
    let now = d.out().swap_remove(0);
    let after = off(&now, &ground, c, r * 1.1);
    assert!(after < 0.07, "healed: {after}");
    // nothing else has changed
    let moved = now.px.iter().zip(&was.px).enumerate().filter(|(k, (a, b))| (0..3).any(|c| (a[c] - b[c]).abs() > 2e-3) && !in_spot(((*k as u32 % now.w) as f32 + 0.5) / 600.0, ((*k as u32 / now.w) as f32 + 0.5) / 400.0, c, r * 1.2 + 0.006)).count();
    assert_eq!(moved, 0, "pixels beside the spot");
    let told = &d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["repaired"][0];
    assert_eq!((&told["how"], &told["on"]), (&json!("heal"), &json!(true)), "{told}");
    // off and on again
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "spot": 1, "off": true}));
    assert!(apart(&d.out().swap_remove(0), &was) < 2e-3, "off");
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "spot": 1, "off": false}));
    assert!(apart(&d.out().swap_remove(0), &now) < 2e-3, "on");
    // a clone is what lies there, pixel by pixel
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "spot": 1, "how": "clone"}));
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "spot": 1, "source": [0.3, 0.7]}));
    let now = d.out().swap_remove(0);
    for (dx, dy) in [(0, 0), (5, 3), (-6, 4)] {
        let at = |x: f32, y: f32| now.px[((y * 400.0) as i32 + dy) as usize * 600 + ((x * 600.0) as i32 + dx) as usize];
        let (a, b) = (at(0.6, 0.4), at(0.3, 0.7));
        assert!((0..3).all(|k| (a[k] - b[k]).abs() < 0.003), "{a:?} {b:?}")
    }
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "spot": 1, "remove_it": true}));
    assert!(apart(&d.out().swap_remove(0), &was) < 2e-3, "gone");
}
#[test]
fn what_is_removed_goes_on_as_its_surroundings_do() {
    // a thick bar over the stripes
    let bar = |x: f32, y: f32| (0.44..0.5).contains(&x) && (0.2..0.8).contains(&y);
    let d = desk("remove", 1, &move |_, x, y| if bar(x, y) { [0.8, 0.1, 0.1] } else { ground(x, y) });
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "points": [[0.47, 0.22], [0.47, 0.78]], "radius": 0.065, "soft": 0.1}));
    let now = d.out().swap_remove(0);
    for y in [0.3, 0.5, 0.7] {
        let e = off(&now, &ground, [0.47, y], 0.05);
        assert!(e < 0.05, "at {y}: {e}");
        // and the stripes are there: as rough as they are elsewhere
        let rough = |x: f32| { let v: Vec<f32> = (0..24).map(|k| at(&now, x + k as f32 / 600.0, y)[1]).collect(); v.windows(2).map(|w| (w[0] - w[1]).abs()).sum::<f32>() };
        let (here, there) = (rough(0.45), rough(0.7));
        assert!(here > there * 0.6, "soft at {y}: {here} against {there}")
    }
}
/// A wall above, a lawn below: what stood before both is gone, and the edge between them goes on.
fn yard(x: f32, y: f32) -> [f32; 3] {
    let n = ((x * 300.0).sin() * (y * 220.0).cos() + (x * 117.0 + y * 91.0).sin()) * 0.5;
    // (the ground rises a little, and the light falls off to one side)
    let k = 1.0 - 0.15 * x;
    if y < 0.55 { [0.62 * k, 0.54 * k, 0.46 * k].map(|v| v + if (y * 400.0) as i32 % 20 < 2 { -0.1 } else { 0.012 * n }) } else { [0.26 * k + 0.05 * n, 0.45 * k + 0.06 * n, 0.14 * k + 0.02 * n] }
}
#[test]
fn the_edge_behind_a_thing_goes_on() {
    let thing = |x: f32, y: f32| (0.42..0.58).contains(&x) && (0.42..0.68).contains(&y);
    let d = desk("yard", 1, &move |_, x, y| if thing(x, y) { [0.85, 0.1, 0.12] } else { yard(x, y) });
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "points": [[0.45, 0.46], [0.55, 0.46], [0.55, 0.55], [0.45, 0.55], [0.45, 0.64], [0.55, 0.64]], "radius": 0.075, "soft": 0.1}));
    let now = d.out().swap_remove(0);
    for x in [0.44, 0.5, 0.56] {
        // the mean colour of what is above and below the edge, close to it: neither is tinted by the other, nor by what is gone
        for (y, what) in [(0.46, "wall"), (0.525, "wall at the edge"), (0.575, "lawn at the edge"), (0.65, "lawn")] {
            let (mut s, mut n) = ([0f32; 3], 0.0);
            for j in -6..=6 {
                for i in -14..=14 {
                    let (u, v) = (x + i as f32 / 600.0, y + j as f32 / 400.0);
                    let (a, b) = (at(&now, u, v), yard(u, v));
                    (0..3).for_each(|k| s[k] += a[k] - b[k]);
                    n += 1.0
                }
            }
            let e = s.map(|v| (v / n).abs()).into_iter().fold(0.0, f32::max);
            assert!(e < 0.05, "{what} at {x}: {e}")
        }
    }
    // another result is made from elsewhere
    let of = |d: &Desk| {
        let p = d.f.app.project();
        let id: u64 = d.clips[0].trim_start_matches("clip:").parse().unwrap();
        let c = p.sequences.values().find_map(|s| s.clip(id).cloned()).unwrap();
        let s = pn_commands::tools::photo_repair::of(&c).remove(0);
        let (p, v) = (s.patches.clone().unwrap(), s.patches.unwrap().ways());
        let far = |w: [i16; 2]| [0, 1].map(|k| w[k] as f32 / p.part.max(1) as f32 * (p.area[k + 2] - p.area[k]) / [p.w, p.h][k] as f32);
        v.into_iter().map(|w| w.map(far)).collect::<Vec<_>>()
    };
    let was = of(&d);
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "spot": 1, "again": true}));
    let now = of(&d);
    let moved = was.iter().zip(&now).filter(|(a, b)| a.zip(**b).is_some_and(|(a, b)| (a[0] - b[0]).hypot(a[1] - b[1]) > 0.03)).count() as f32 / was.iter().flatten().count() as f32;
    assert!(moved > 0.7, "only {moved} of it comes from elsewhere");
    // nothing stands out on a lawn
    let e = d.f.no("photo", json!({"op": "repair", "ids": [d.clips[0]], "points": [[0.2, 0.8]], "radius": 0.03, "whole": true}));
    assert!(e.contains("stands out"), "{e}");
}
/// An evening sky, of other colours to each side, with twigs before it that a stroke goes over: it goes on behind them from what is around, without an edge and without a twig,
/// as it is in a photo that has none, and so it is when the photo is developed, where a little difference of colours becomes much.
#[test]
fn a_sky_goes_on_behind_twigs() {
    fn sky(x: f32, y: f32) -> [f32; 3] {
        let cloud = 0.015 * ((x * 7.0 + y * 3.0).sin() + (y * 9.0 - x * 2.0).cos());
        [0.26 + 0.55 * x + 0.06 * y + cloud, 0.42 + 0.2 * x + 0.05 * y + cloud, 0.72 - 0.25 * x + cloud]
    }
    let grain = |x: f32, y: f32| ((x * 7698.0 + y * 4126.0).sin() * 43758.547).fract() * 0.01;
    let twig = |x: f32, y: f32| x < 0.5 && ((((x * 1.5 + y * 0.5 + 0.03 * (y * 19.0).sin()) * 11.0).fract() - 0.5).abs() < 0.04 || (((y - x * 0.4 + 0.03 * (x * 23.0).sin()) * 9.0).fract() - 0.5).abs() < 0.03);
    let d = desk("twigs", 2, &move |i, x, y| if i == 0 && twig(x, y) { [0.16, 0.13, 0.12] } else { sky(x, y).map(|v| v + grain(x, y)) });
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "points": [[0.12, 0.14], [0.36, 0.14], [0.36, 0.3], [0.12, 0.3], [0.12, 0.4], [0.36, 0.4]], "radius": 0.11, "soft": 0.1, "whole": false}));
    // how far it is off from the other photo, on the whole and at most
    let off = || {
        let v = d.out();
        let (mut worst, mut sum, mut n) = (0f32, 0.0, 0.0);
        // (means over 9 pixels a side: the grain is another one)
        for y in (40..176).step_by(6) {
            for x in (60..228).step_by(6) {
                let mean = |i: &Image| { let mut s = [0f32; 3]; (0..81).for_each(|k| { let p = i.px[(y + k / 9 - 4) * W + x + k % 9 - 4]; (0..3).for_each(|c| s[c] += p[c] / 81.0) }); s };
                let (a, b) = (mean(&v[0]), mean(&v[1]));
                let e = (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max);
                (worst, sum, n) = (worst.max(e), sum + e, n + 1.0);
                assert!(v[0].px[y * W + x][1] > b[1] - 0.12, "a twig at {x}, {y}")
            }
        }
        (sum / n, worst)
    };
    // the same without what says that it is plain: with the colours that are copied
    let copied = || {
        let id: u64 = d.clips[0].trim_start_matches("clip:").parse().unwrap();
        let fx = d.f.app.project().sequences.values().find_map(|s| s.clip(id).cloned()).unwrap().fx[0].clone();
        let mut spots: Value = serde_json::from_str(fx.params.text("spots")).unwrap();
        assert!(spots[0]["patches"].as_object_mut().unwrap().remove("plain").is_some(), "nothing is plain");
        d.f.call("param_set", json!({"timeline": "A", "target": format!("fx:{}", fx.id), "values": {"spots": spots.to_string()}}));
        let o = off();
        d.f.undo();
        o
    };
    for (what, values, most) in [("as it is", json!({}), 0.015), ("developed", json!({"exposure": -0.3, "contrast": 40, "saturation": 20}), 0.04)] {
        if what == "developed" {
            d.photo(json!({"op": "edit", "ids": d.clips, "values": values}));
        }
        let (now, with) = (off(), copied());
        println!("{what}: off by {now:?}, with the colours that are copied by {with:?}");
        assert!(now.0 < most && now.1 < most * 4.0, "{what}: it is off by {} on the whole and {} at most", now.0, now.1);
        assert!(now.0 < with.0 * 0.7, "{what}: off by {} on the whole, with the colours that are copied by {}", now.0, with.0)
    }
}
/// A hill under an evening sky that is of other colours to each side.
fn hill(x: f32, y: f32) -> [f32; 3] {
    let grain = ((x * 7698.0 + y * 4126.0).sin() * 43758.547).fract() * 0.01;
    if y < hilltop(x) {
        return [0.2 + 0.5 * x + 0.15 * y + grain, 0.36 + 0.22 * x + 0.12 * y + grain, 0.74 - 0.2 * x + grain];
    }
    let clump = ((((x * 85.0).floor() * 12.9898 + (y * 80.0).floor() * 78.233).sin() * 43758.547).fract() - 0.5) * 0.12;
    [0.34 + clump + grain, 0.36 + clump + grain, 0.16 + clump * 0.7 + grain]
}
fn hilltop(x: f32) -> f32 {
    0.56 + 0.06 * (x - 0.5) + 0.01 * (x * 30.0).sin()
}
/// A pole that stands half before a sky and half before a hill: where it was the sky goes on as it is in a photo without it, up to the edge of the hill, also when the photo is
/// developed; and the edge goes on.
#[test]
fn a_sky_goes_on_down_to_the_edge_of_a_hill() {
    let pole = |x: f32, y: f32| (x - 0.4).abs() < 0.014 && (0.14..0.9).contains(&y);
    let d = desk("hill", 2, &move |i, x, y| if i == 0 && pole(x, y) { [0.16, 0.15, 0.17] } else { hill(x, y) });
    let o = d.photo(json!({"op": "repair", "ids": [d.clips[0]], "points": [[0.4, 0.16], [0.4, 0.88]], "radius": 0.06, "soft": 0.1, "whole": false}));
    assert!(o["left"].is_null(), "all of it was painted over: {o}");
    // how far it is off from the other photo above the edge, on the whole and at most (means over 5 pixels a side: the grain is another one), and where the edge is off
    let off = || {
        let v = d.out();
        let (mut worst, mut sum, mut n) = (0f32, 0.0, 0.0);
        let columns = || (218..264).step_by(4);
        for x in columns() {
            let end = (hilltop((x as f32 + 0.5) / W as f32) * H as f32) as usize - 6;
            for y in (50..end).step_by(4) {
                let mean = |i: &Image| { let mut s = [0f32; 3]; (0..25).for_each(|k| { let p = i.px[(y + k / 5 - 2) * W + x + k % 5 - 2]; (0..3).for_each(|c| s[c] += p[c] / 25.0) }); s };
                let (a, b) = (mean(&v[0]), mean(&v[1]));
                let e = (0..3).map(|c| (a[c] - b[c]).abs()).fold(0.0, f32::max);
                (worst, sum, n) = (worst.max(e), sum + e, n + 1.0)
            }
        }
        // (the sky is bluer than it is green)
        let edge = |i: &Image, x: usize| (100..H - 40).find(|y| (0..3).all(|k| { let p = i.px[(y + k) * W + x]; p[2] < p[1] })).unwrap_or(0) as i32;
        let steps: Vec<i32> = columns().map(|x| edge(&v[0], x) - edge(&v[1], x)).collect();
        (sum / n, worst, steps)
    };
    let spots = || -> (Value, u64) {
        let id: u64 = d.clips[0].trim_start_matches("clip:").parse().unwrap();
        let fx = d.f.app.project().sequences.values().find_map(|s| s.clip(id).cloned()).unwrap().fx[0].clone();
        (serde_json::from_str(fx.params.text("spots")).unwrap(), fx.id)
    };
    // the same with the colours that are copied
    let copied = || {
        let (mut v, fx) = spots();
        let p = v[0]["patches"].as_object_mut().unwrap();
        let cells = p["cells"].as_str().unwrap().split_once(" ~ ").expect("no part of it is sky").0.to_string();
        assert!(p.remove("plain").is_some(), "no part of it is plain");
        p.insert("cells".into(), json!(cells));
        d.f.call("param_set", json!({"timeline": "A", "target": format!("fx:{fx}"), "values": {"spots": v.to_string()}}));
        let o = off();
        d.f.undo();
        o
    };
    for (what, values, most) in [("as it is", json!({}), 0.012), ("developed", json!({"exposure": -0.3, "contrast": 40, "saturation": 20}), 0.03)] {
        if what == "developed" {
            d.photo(json!({"op": "edit", "ids": d.clips, "values": values}));
        }
        let (now, with) = (off(), copied());
        println!("{what}: off by {now:?}, with the colours that are copied by {with:?}");
        assert!(now.0 < most && now.1 < most * 4.0, "{what}: the sky is off by {} on the whole and {} at most", now.0, now.1);
        assert!(now.0 < with.0 && now.1 < with.1 * 0.5, "{what}: off by {now:?}, with the colours that are copied by {with:?}");
        assert!(now.2.iter().all(|v| v.abs() <= 5) && now.2.windows(2).all(|w| (w[0] - w[1]).abs() <= 4), "{what}: the edge of the hill is off by {:?}", now.2)
    }
}
/// Of a pole of which a stroke covers the upper part, the answer says that it goes on beyond it, and where; of one that is covered it says nothing.
#[test]
fn what_hangs_in_the_air_is_told() {
    let pole = |x: f32, y: f32| (x - 0.4).abs() < 0.014 && (0.14..0.9).contains(&y);
    let d = desk("hangs", 1, &move |_, x, y| if pole(x, y) { [0.16, 0.15, 0.17] } else { hill(x, y) });
    let o = d.photo(json!({"op": "repair", "ids": [d.clips[0]], "points": [[0.4, 0.16], [0.4, 0.4]], "radius": 0.05, "whole": false}));
    assert!(o["left"].as_str().unwrap_or("").contains("goes on beyond"), "{o}");
    let q = o["left_at"][0].as_array().unwrap().iter().map(|v| v.as_f64().unwrap()).collect::<Vec<_>>();
    assert!((q[0] - 0.4).abs() < 0.02 && (q[1] - 0.455).abs() < 0.03, "it ends at {q:?}");
    let told = |d: &Desk| d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["repaired"][0].clone();
    assert!(told(&d)["left"].is_string() && told(&d)["left_at"].is_array(), "{}", told(&d));
    // painted over to its foot it is gone
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "spot": 1, "points": [[0.4, 0.16], [0.4, 0.88]], "radius": 0.06, "whole": false}));
    assert!(told(&d)["left"].is_null(), "{}", told(&d))
}
/// A stroke over a good part of somebody takes all of them, unless it is said that only that part is meant.
#[test]
fn a_stroke_is_a_hint() {
    let (w, h) = (1440u32, 1080u32);
    let (head, size) = ([0.5, 0.36], 0.11);
    let p = people::portrait(w, h, &[people::Place { who: people::Person::cast(1), head, size }], 1.0);
    let d = desk("hint", 1, GREY);
    let f = d.f.dir.join("somebody.png");
    let px = p.bgra.chunks(4).map(|c| [c[2], c[1], c[0]].map(|v| v as f32 / 255.0)).map(|c| [c[0], c[1], c[2], 1.0]).collect();
    pn_media::save_image(&f, &Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Png8, 1.0).unwrap();
    let m = d.f.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let c = d.photo(json!({"op": "album", "name": "B", "ids": [m]}))["added"][0]["clip"].clone();
    let stroke = [[0.46, 0.40], [0.46, 0.66], [0.54, 0.66], [0.54, 0.40]];
    let s = pn_vision::heal::Spot { points: stroke.map(|q| q.map(|v| v as f32)).to_vec(), radius: 0.09, ..Default::default() };
    let pn_vision::heal::Thing { mask: who, under: covered, .. } = pn_vision::heal::thing(&p, &s, None).unwrap().expect("somebody");
    println!("{covered} of them is under the stroke");
    assert!((0.32..0.58).contains(&covered), "{covered}");
    let out = || { let o = d.photo(json!({"op": "export", "ids": [c], "folder": d.f.dir.join("hint"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true})); pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap() };
    let was = out();
    // what of them is well outside of the stroke
    let line = |q: [f32; 2]| stroke.windows(2).map(|s| { let (a, b) = (s[0].map(|v| v as f32), s[1].map(|v| v as f32)); let k = (((q[0] - a[0]) * (b[0] - a[0]) * 1.78 + (q[1] - a[1]) * (b[1] - a[1])) / ((b[0] - a[0]).powi(2) * 1.78 + (b[1] - a[1]).powi(2)).max(1e-9)).clamp(0.0, 1.0); ((q[0] - a[0] - k * (b[0] - a[0])) * 1.333).hypot(q[1] - a[1] - k * (b[1] - a[1])) }).fold(f32::MAX, f32::min);
    let rest: Vec<[f32; 2]> = (0..60 * 60).map(|i| [((i % 60) as f32 + 0.5) / 60.0, ((i / 60) as f32 + 0.5) / 60.0]).filter(|q| who.at(*q) > 0.95 && line(*q) > 0.15).collect();
    assert!(rest.len() > 20, "{}", rest.len());
    for (whole, all) in [(None, true), (Some(false), false)] {
        let mut a = json!({"op": "repair", "ids": [c], "points": stroke, "radius": 0.09});
        if let Some(v) = whole {
            a["whole"] = json!(v)
        }
        d.photo(a);
        let now = out();
        let gone = rest.iter().filter(|q| { let (a, b) = (at(&was, q[0], q[1]), at(&now, q[0], q[1])); (0..3).any(|k| (a[k] - b[k]).abs() > 0.05) }).count() as f32 / rest.len() as f32;
        println!("{whole:?}: {gone} of what is beside the stroke has changed");
        assert!((gone > 0.8) == all && (gone < 0.2) != all, "{whole:?}: {gone}");
        d.f.undo()
    }
}
/// Twice as much is twice as far.
#[test]
fn a_mask_can_do_more_than_all_of_it() {
    let d = desk("more", 1, GREY);
    let (was, all) = ends(&d);
    d.photo(json!({"op": "edit", "ids": [d.clips[0]], "alone": true, "values": {"exposure": 2.0 * UP}}));
    let twice = d.out().swap_remove(0);
    d.photo(json!({"op": "edit", "ids": [d.clips[0]], "alone": true, "values": {"exposure": 0}}));
    let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "radial", "points": [[0.5, 0.5], [0.7, 0.8]], "soft": 0.05, "values": {"exposure": UP}, "amount": 200}));
    let now = d.out().swap_remove(0);
    let (a, b) = (at(&now, 0.5, 0.5)[1], at(&twice, 0.5, 0.5)[1]);
    assert!(b > at(&all, 0.5, 0.5)[1] + 0.05 && (a - b).abs() < 0.03, "{a}, not {b}");
    near(share(&was, &all, &now, 0.9, 0.5), 0.0, "beside it");
    assert_eq!(d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["masks"][0]["amount"], 200.0, "{m}");
    let e = d.f.no("photo", json!({"op": "mask", "ids": [d.clips[0]], "mask": m["mask"], "amount": 201}));
    assert!(e.contains("0 to 200"), "{e}");
}
#[test]
fn a_stroke_keeps_to_the_edge_of_what_it_is_over() {
    let two = |x: f32| if x < 0.5 { [0.3, 0.42, 0.6] } else { [0.55, 0.45, 0.25] };
    let d = desk("edges", 1, &move |_, x, _| two(x));
    let was = d.out().swap_remove(0);
    for edges in [false, true] {
        let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "brush", "points": [[0.46, 0.3], [0.46, 0.7]], "radius": 0.1, "soft": 0, "to_edges": edges, "values": {"exposure": UP}}));
        let now = d.out().swap_remove(0);
        let moved = |x: f32| (at(&now, x, 0.5)[1] - at(&was, x, 0.5)[1]).abs() > 0.05;
        assert_eq!([0.41, 0.48, 0.515, 0.6].map(moved), [true, true, !edges, false], "to_edges {edges}");
        d.f.call("grade_node", json!({"op": "remove", "node": m["mask"], "timeline": "A"}));
    }
}
/// Something that is painted over roughly is taken whole, in every photo of a set where it is there; with `alone` in that one.
#[test]
fn a_thing_is_taken_whole_in_every_photo_of_a_set() {
    // (a ball that rolls)
    const BALL: [[f32; 2]; 3] = [[0.4, 0.5], [0.46, 0.52], [0.52, 0.5]];
    let d = desk("thing", 3, &|i, x, y| {
        let g = ground(x, y).map(|v| v * 0.7);
        let k = 0.8 - ((x - BALL[i][0]) * 1.5).hypot(y - BALL[i][1] + 0.06) * 2.0;
        if in_spot(x, y, BALL[i], 0.16) { [k, k * 0.25, k * 0.15] } else { [g[0] * 0.8, g[1], g[2] * 0.8] }
    });
    d.set();
    let was = d.out();
    let line = json!([[0.36, 0.47], [0.43, 0.52]]);
    let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "object", "points": line, "radius": 0.06, "values": {"exposure": UP}}));
    assert!(m["found"].as_array().unwrap().iter().all(|f| (0.03..0.08).contains(&f["covers"].as_f64().unwrap())) && m["masks"][0]["photos"] == 3, "{m}");
    let now = d.out();
    let changed = |now: &[Image], i: usize, x: f32, y: f32| (at(&now[i], x, y)[1] - at(&was[i], x, y)[1]).abs() > 0.01;
    for (i, c) in BALL.iter().enumerate() {
        for (dx, dy) in [(0.0, 0.0), (0.09, 0.0), (-0.09, 0.0), (0.0, 0.13), (0.0, -0.13)] {
            assert!(changed(&now, i, c[0] + dx, c[1] + dy), "the ball of photo {i} at {dx} {dy}")
        }
        for (dx, dy) in [(0.13, 0.0), (-0.13, 0.0), (0.0, 0.2), (0.0, -0.2)] {
            assert!(!changed(&now, i, c[0] + dx, c[1] + dy), "beside the ball of photo {i} at {dx} {dy}")
        }
    }
    let told = d.photo(json!({"op": "get", "ids": [d.clips[1]]}))["photos"][0]["masks"].clone();
    assert_eq!(told[0]["parts"][0]["part"], "object", "{told}");
    // and it is told in how many of them it was found
    assert_eq!((&told[0]["found_in"], &told[0]["not_in"]), (&json!(3), &json!([])), "{told}");
    d.f.undo();
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "object", "alone": true, "points": line, "radius": 0.06, "values": {"exposure": UP}}));
    let now = d.out();
    assert!(changed(&now, 0, BALL[0][0], BALL[0][1]) && !changed(&now, 1, BALL[1][0], BALL[1][1]), "of one photo alone");
    d.f.undo();
    // where nothing is there is nothing
    let no = d.f.no("photo", json!({"op": "mask", "ids": [d.clips[0]], "part": "object", "points": [[0.85, 0.8], [0.9, 0.85]], "radius": 0.03}));
    assert!(no.contains("stands out as one thing"), "{no}")
}
#[test]
fn a_red_eye_becomes_dark() {
    let d = desk("red", 1, &|_, x, y| if in_spot(x, y, [0.5, 0.5], 0.02) { [0.75, 0.12, 0.1] } else { [0.5, 0.45, 0.4] });
    let e = d.f.no("photo", json!({"op": "repair", "ids": [d.clips[0]], "how": "red_eye"}));
    assert!(e.contains("no red eye"), "{e}");
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "how": "red_eye", "points": [[0.5, 0.5]], "radius": 0.03}));
    let now = d.out().swap_remove(0);
    let (p, skin) = (at(&now, 0.5, 0.5), at(&now, 0.5, 0.535));
    assert!((p[0] - p[1]).abs() < 0.05 && p[0] < 0.2, "{p:?}");
    assert!((skin[0] - 0.5).abs() < 0.01, "what is not red stays: {skin:?}");
}
/// Dust is at the same place of every photo, a bird is not; it goes from all of them, each from its own surroundings.
#[test]
fn dust_goes_from_every_photo_of_a_set() {
    const DUST: [[f32; 2]; 2] = [[0.25, 0.2], [0.7, 0.35]];
    let sky = |i: usize, x: f32, y: f32| { let k = 0.6 + 0.1 * y + 0.05 * i as f32 + 0.02 * x; [k * 0.7, k * 0.85, k] };
    let d = desk("dust", 3, &move |i, x, y| {
        let c = sky(i, x, y);
        let one = |q: [f32; 2], r: f32| (1.0 - ((x - q[0]) * 1.5).hypot(y - q[1]) / r).clamp(0.0, 1.0);
        let dark = DUST.iter().map(|q| one(*q, 0.012)).fold(0.0, f32::max) * 0.25 + if i == 1 { one([0.5, 0.15], 0.012) * 0.3 } else { 0.0 };
        c.map(|v| v * (1.0 - dark))
    });
    d.set();
    let o = d.photo(json!({"op": "repair", "ids": [d.clips[0]], "how": "dust"}));
    assert_eq!(o["places"], 6, "{o}");
    let now = d.out();
    for (i, p) in now.iter().enumerate() {
        for q in DUST {
            let e = off(p, &|x, y| sky(i, x, y), q, 0.01);
            assert!(e < 0.012, "photo {i} at {q:?}: {e}")
        }
    }
    assert!(off(&now[1], &|x, y| sky(1, x, y), [0.5, 0.15], 0.004) > 0.08, "the bird stays");
    // one of them goes: in all photos
    let o = d.photo(json!({"op": "repair", "ids": [d.clips[2]], "spot": 1, "remove_it": true}));
    assert_eq!(o["photos"], 3, "{o}");
    for k in 0..3 {
        assert_eq!(d.photo(json!({"op": "get", "ids": [d.clips[k]]}))["photos"][0]["repaired"].as_array().unwrap().len(), 1)
    }
}
/// What touches the rim of a place has no part in its light.
#[test]
fn a_thing_beside_a_spot_leaves_no_light_in_it() {
    let twig = |x: f32, y: f32| (0.527..0.56).contains(&x) && y > 0.2;
    let sky = |x: f32, y: f32| { let k = 0.55 + 0.1 * y + 0.05 * x; [k * 0.8, k * 0.9, k] };
    let d = desk("beside", 1, &move |_, x, y| if in_spot(x, y, [0.5, 0.5], 0.03) { [0.1; 3] } else if twig(x, y) { [0.05, 0.04, 0.03] } else { sky(x, y) });
    d.photo(json!({"op": "repair", "ids": [d.clips[0]], "how": "heal", "points": [[0.5, 0.5]], "source": [0.25, 0.5], "radius": 0.045, "soft": 0.1}));
    let now = d.out().swap_remove(0);
    // the worst place inside of it
    let e = (0..40).map(|k| { let (x, y) = (0.5 + 0.024 * (k as f32 * 0.7).cos(), 0.5 + 0.034 * (k as f32 * 0.7).sin()); (at(&now, x, y)[1] - sky(x, y)[1]).abs() }).fold(0.0, f32::max);
    println!("off by {e}");
    assert!(e < 0.06, "{e}");
}
/// What is found is found in each photo of a set: the sky ends where it ends there.
#[test]
fn the_sky_of_a_set_is_found_in_each_photo() {
    let ends = |i: usize| 0.4 + 0.2 * i as f32;
    let d = desk("sky", 2, &move |i, x, y| {
        let h = ends(i);
        if y < h {
            let k = y / h;
            [0.28 + 0.4 * k, 0.48 + 0.32 * k, 0.86 + 0.06 * k]
        } else {
            // a meadow with stones
            let n = ((x * 91.7).sin() * (y * 73.1).cos() + (x * 37.0 + y * 211.0).sin() * 0.6) * 0.08;
            [0.2 + n, 0.27 + n, 0.1 + n * 0.5]
        }
    });
    let was = d.out();
    d.set();
    let o = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "sky", "values": {"exposure": -1.0}}));
    assert_eq!(o["found"].as_array().unwrap().len(), 2, "{o}");
    let now = d.out();
    for i in 0..2 {
        let moved = |y: f32| (at(&was[i], 0.3, y)[2] - at(&now[i], 0.3, y)[2]).abs();
        let h = ends(i);
        assert!(moved(h - 0.06) > 0.1, "photo {i}, above its horizon: {}", moved(h - 0.06));
        assert!(moved(h + 0.06) < 0.03, "photo {i}, below it: {}", moved(h + 0.06));
    }
}
/// It is told in how many photos of a set a part was found, and which have none of it.
#[test]
fn a_set_says_where_a_part_was_not_found() {
    let d = desk("told", 3, &|i, x, y| {
        let n = ((x * 91.7).sin() * (y * 73.1).cos() + (x * 37.0 + y * 211.0).sin() * 0.6) * 0.08;
        if y < 0.5 && i != 1 { [0.28 + 0.8 * y, 0.48 + 0.64 * y, 0.86 + 0.12 * y] } else { [0.2 + n, 0.27 + n, 0.1 + n * 0.5] }
    });
    d.set();
    let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "sky", "values": {"exposure": -1.0}}));
    let told = d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["masks"][0].clone();
    assert_eq!((&told["found_in"], &told["not_in"]), (&json!(2), &json!([d.clips[1]])), "{told} {m}");
    // of what is drawn nothing is told
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "radial"}));
    let told = d.photo(json!({"op": "get", "ids": [d.clips[0]]}))["photos"][0]["masks"][1].clone();
    assert!(told.get("found_in").is_none(), "{told}")
}
/// What a photo has as a whole a part can have by itself: in each photo of a set, and beside the part nothing changes.
#[test]
fn texture_and_the_like_stay_inside_of_a_part() {
    let d = desk("inside", 2, &|i, x, y| {
        let g = 0.38 + 0.06 * ((x * 500.0).sin() * (y * 330.0).sin()) + 0.1 * (x * 17.0 + i as f32).sin() + 0.05 * (y * 60.0).cos();
        [g, g * 0.96, g * 0.9]
    });
    d.set();
    let was = d.out();
    let mut bad = vec![];
    for (k, v) in [("texture", -90), ("clarity", 90), ("dehaze", 70), ("grain", 90), ("sharpening", 100), ("nr_luma", 100)] {
        d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "linear", "points": [[0.45, 0.5], [0.55, 0.5]], "values": {k: v}}));
        for (i, (a, b)) in was.iter().zip(&d.out()).enumerate() {
            // where the part is whole, and well behind its end
            let most = |from: f32, to: f32| a.px.iter().zip(&b.px).enumerate().filter(|(n, _)| (from..to).contains(&((n % W) as f32 / W as f32))).map(|(_, (a, b))| (a[1] - b[1]).abs()).fold(0.0, f32::max);
            let (within, beside) = (most(0.05, 0.4), most(0.62, 1.0));
            println!("{k}, photo {i}: {within:.4} within, {beside:.4} beside");
            if within < 0.012 || beside > 0.001 {
                bad.push(format!("{k}, photo {i}: {within:.4} within, {beside:.4} beside"))
            }
        }
        d.f.undo();
    }
    assert!(bad.is_empty(), "{bad:#?}");
    // what is of the edges of a photo no part has
    let e = d.f.app.call(&pn_commands::Ctx::none(), "photo", json!({"op": "mask", "ids": [d.clips[0]], "part": "linear", "values": {"vignette": 50}}));
    assert!(format!("{:#}", e.err().unwrap()).contains("a mask has no 'vignette'"));
}

/// A mask has a range of light and one of colour: it is where both are, whichever came first; one of them goes, and the other one stays.
#[test]
fn two_ranges_hold_both() {
    // orange and blue, bright above and dark below
    const TWO: [[f32; 3]; 2] = [[0.9, 0.5, 0.2], [0.4, 0.55, 0.95]];
    let d = desk("both", 2, &|_, x, y| TWO[(x >= 0.5) as usize].map(|v| v * if y < 0.5 { 1.0 } else { 0.55 }));
    // (half way between the lighter one below and the darker one above)
    let l = |k: f32| TWO.map(|c| light(c.map(|v| v * k)));
    let from = (l(0.55)[0].max(l(0.55)[1]) + l(1.0)[0].min(l(1.0)[1])) / 2.0;
    let (was, all) = ends(&d);
    let id = d.clips[0].clone();
    let seen = |i: usize| {
        let o = d.out().swap_remove(i);
        [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)].map(|(x, y)| share(&was, &all, &o, x, y))
    };
    let is = |i: usize, want: [f32; 4], what: &str| { let v = seen(i); v.iter().zip(want).for_each(|(a, b)| near(*a, b, &format!("{what} {v:?}"))) };
    let told = || d.photo(json!({"op": "get", "ids": [id]}))["photos"][0]["masks"].clone();
    let steps: [(&str, &str, Value, [f32; 4]); 4] = [
        ("light", "color", json!({"join": "intersect"}), [1.0, 0.0, 0.0, 0.0]),
        ("color", "light", json!({"join": "intersect"}), [1.0, 0.0, 0.0, 0.0]),
        ("light", "color", json!({"join": "subtract"}), [0.0, 1.0, 0.0, 0.0]),
        ("color", "light", json!({"join": "subtract"}), [0.0, 0.0, 1.0, 0.0]),
    ];
    for (a, b, join, want) in steps {
        let of = |part: &str| if part == "light" { json!({"part": "light", "tones": [from, 1.0], "soft": 0.02}) } else { json!({"part": "color", "points": [[0.25, 0.25]], "width": 30}) };
        let with = |x: Value, y: &Value| { let mut x = x; x.as_object_mut().unwrap().extend(y.as_object().unwrap().clone()); x };
        let m = d.photo(with(of(a), &json!({"op": "mask", "ids": [id], "alone": true, "values": {"exposure": UP}})))["mask"].clone();
        d.photo(with(with(of(b), &join), &json!({"op": "mask", "ids": [id], "mask": m})));
        is(0, want, &format!("{a} {b} {join}"));
        let t = told();
        assert!(t.as_array().unwrap().len() == 1 && t[0]["parts"].as_array().unwrap().len() == 2, "{t}");
        // the second one is changed in its place
        if b == "light" {
            d.photo(json!({"op": "mask", "ids": [id], "mask": m, "part": "light", "tones": [0.0, 1.0]}));
            is(0, if join["join"] == "subtract" { [0.0; 4] } else { [1.0, 0.0, 1.0, 0.0] }, "all tones");
            d.photo(with(of(b), &json!({"op": "mask", "ids": [id], "mask": m})));
            is(0, want, "as before");
        }
        // another photo gets both
        d.photo(json!({"op": "paste", "from": id, "ids": [d.clips[1]], "alone": true, "what": ["masks"]}));
        is(1, want, "pasted");
        // what came first goes: the other one stays
        d.photo(json!({"op": "mask", "ids": [id], "mask": m, "part": a, "remove_it": true}));
        let t = told();
        assert!(t[0]["parts"].as_array().unwrap().len() == 1 && t[0]["parts"][0]["part"] == b, "{t}");
        let one = match (b, join["join"] == "subtract") {
            ("light", false) => [1.0, 1.0, 0.0, 0.0],
            ("light", true) => [0.0, 0.0, 1.0, 1.0],
            (_, false) => [1.0, 0.0, 1.0, 0.0],
            _ => [0.0, 1.0, 0.0, 1.0],
        };
        is(0, one, "what is left");
        // the mask goes, and nothing of it is left
        d.f.call("grade_node", json!({"op": "remove", "node": m, "timeline": "A"}));
        assert!(told().as_array().is_none_or(Vec::is_empty));
        is(0, [0.0; 4], "gone");
    }
}

/// A painted mask that has a range of light and one of colour keeps both where it goes: into a photo of a set, and with its photo into a set.
#[test]
fn a_painted_part_keeps_both_ranges_in_a_set() {
    const TWO: [[f32; 3]; 2] = [[0.9, 0.5, 0.2], [0.4, 0.55, 0.95]];
    let d = desk("painted-both", 4, &|_, x, y| TWO[(x >= 0.5) as usize].map(|v| v * if y < 0.5 { 1.0 } else { 0.55 }));
    let l = |k: f32| TWO.map(|c| light(c.map(|v| v * k)));
    let from = (l(0.55)[0].max(l(0.55)[1]) + l(1.0)[0].min(l(1.0)[1])) / 2.0;
    let (was, all) = ends(&d);
    d.f.call("grade_group", json!({"op": "add", "clips": d.clips[1..3], "name": "G", "timeline": "A"}));
    let is = |i: usize, want: [f32; 4], what: &str| {
        let o = d.out().swap_remove(i);
        let v = [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)].map(|(x, y)| share(&was, &all, &o, x, y));
        v.iter().zip(want).for_each(|(a, b)| near(*a, b, &format!("{what} {v:?}")))
    };
    // no second range is left without its mask
    let tidy = |what: &str| {
        let p = d.f.app.project();
        let ids: Vec<u64> = d.clips.iter().map(|c| c.trim_start_matches("clip:").parse().unwrap()).collect();
        let clips = p.sequences.values().flat_map(|s| ids.iter().filter_map(|c| s.clip(*c)?.grade.clone()).collect::<Vec<_>>());
        for g in clips.chain(p.groups.iter().filter_map(|g| g.post.clone())) {
            for n in g.nodes.iter().filter(|n| n.label == pn_model::edit::SECOND_RANGE) {
                assert!(g.nodes.iter().any(|m| m.key_in == n.id), "{what}: a range without its mask")
            }
        }
    };
    let want = [1.0, 0.0, 0.0, 0.0];
    let ring = json!([[0.25, 0.25], [0.75, 0.25], [0.75, 0.75], [0.25, 0.75]]);
    let m = d.photo(json!({"op": "mask", "ids": [d.clips[0]], "part": "brush", "points": ring, "radius": 0.08, "soft": 0, "values": {"exposure": UP}}))["mask"].clone();
    is(0, [1.0; 4], "painted");
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "mask": m, "part": "light", "join": "intersect", "tones": [from, 1.0], "soft": 0.02}));
    d.photo(json!({"op": "mask", "ids": [d.clips[0]], "mask": m, "part": "color", "join": "intersect", "points": [[0.25, 0.25]], "width": 30}));
    is(0, want, "both");
    // into a photo of a set
    d.photo(json!({"op": "paste", "from": d.clips[0], "ids": [d.clips[1]], "what": ["masks"]}));
    is(1, want, "pasted into a set");
    is(2, [0.0; 4], "the other one of the set");
    tidy("pasted");
    // from a photo of a set, and once more over itself
    d.photo(json!({"op": "paste", "from": d.clips[1], "ids": [d.clips[2]], "what": ["masks"]}));
    is(2, want, "pasted within the set");
    d.photo(json!({"op": "paste", "from": d.clips[0], "ids": [d.clips[1]], "what": ["masks"]}));
    is(1, want, "pasted again");
    tidy("again");
    // with its photo into a set
    d.photo(json!({"op": "join", "ids": [d.clips[0]], "to": d.clips[3]}));
    is(0, want, "joined");
    is(3, [0.0; 4], "what it was joined to");
    tidy("joined");
}
