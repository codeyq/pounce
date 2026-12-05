//! Parts of a photo that are changed by themselves, alone and in a set, and what is repaired in it.
mod cutting;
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
        (json!({"part": "people"}), "nobody was recognised"),
        (json!({"part": "lips"}), "no face"),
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
