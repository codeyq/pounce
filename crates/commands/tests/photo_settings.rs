//! What was done to a photo, on its way: pasted, taken back, shown without it, turned on its side, and in what is made of it. Beside what judge28_photo.rs asks.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_media::Image;
use serde_json::{Value, json};
use std::path::PathBuf;

fn apart(a: &Image, b: &Image) -> f32 {
    if (a.w, a.h) != (b.w, b.h) {
        return 1.0;
    }
    a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
fn call(d: &Desk, v: Value) -> Value {
    d.f.call("photo", v)
}
fn edit(d: &Desk, clip: &str, values: Value) -> Value {
    call(d, json!({"op": "edit", "ids": [clip], "values": values}))
}
/// Photos of one thing, taken one after the other.
fn burst(n: u32) -> Vec<Taken> {
    (0..n).map(|i| Taken { at: i, light: 2.2, ..USUAL }).collect()
}
/// Camera RAW in an album "A"; each says another white balance.
fn raws(d: &Desk, n: u32, apart: u32) -> Vec<String> {
    let files: Vec<PathBuf> = (0..n).map(|i| {
        let p = d.dir.join(format!("RAW_{i}.DNG"));
        let t = Taken { at: apart * i, ..USUAL };
        dng::write(&p, 600, 400, &format!("2026:05:04 10:{:02}:{:02}", t.at / 60, t.at % 60), |x, y| light(&t, x as f32 / 600.0, y as f32 / 400.0).map(|v| v as f64));
        p
    }).collect();
    let o = d.f.call("media_import", json!({"paths": files}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    let o = call(d, json!({"op": "album", "name": "A", "ids": ids}));
    o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect()
}
fn set(d: &Desk, clips: &[String]) {
    d.f.call("grade_group", json!({"op": "add", "clips": clips, "timeline": "A"}));
}
fn before(d: &Desk, clip: &str) -> pn_model::Project {
    let p = d.f.app.project();
    let id = pn_commands::id_of(&json!(clip)).unwrap();
    let q = p.sequences.values().find(|s| s.clip(id).is_some()).unwrap().id;
    pn_commands::tools::photo_copy::before(&p, q, id).unwrap()
}
fn spots(d: &Desk, clip: &str) -> usize {
    call(d, json!({"op": "get", "ids": [clip]}))["photos"][0]["repaired"].as_array().map_or(0, Vec::len)
}
/// 90 degrees clockwise, taken back.
fn back(i: &Image) -> Image {
    let (w, h) = (i.h, i.w);
    let px = (0..w * h).map(|k| { let (x, y) = (k % w, k / w); i.px[(x * i.w + (i.w - 1 - y)) as usize] }).collect();
    Image { w, h, px, color_space: i.color_space.clone() }
}

/// Camera RAW goes back to how it came in, and is shown so: its white balance, its exposure, a quarter turn.
#[test]
fn camera_raw_goes_back_too() {
    let d = desk("set-raw");
    let c = raws(&d, 1, 500);
    let was = d.out("was");
    let mut bad = vec![];
    for (i, v) in [json!({"white_balance": "shade"}), json!({"raw_exposure": 1.0}), json!({"raw_noise": 80, "raw_sharpness": 0}), json!({"raw_highlights": false}), json!({"turn": 90}), json!({"turn": 90, "crop": [0.0, 0.0, 0.5, 0.5]})].into_iter().enumerate() {
        edit(&d, &c[0], v.clone());
        if v.get("turn").is_none() {
            let b = before(&d, &c[0]);
            d.f.app.engine.doc.edit("before", "", |p| { *p = b.clone(); Ok(()) }).unwrap();
            let off = apart(&d.out(&format!("b{i}"))[0].0, &was[0].0);
            if off > 0.004 { bad.push(format!("before {v}: {off:.3}")) }
            d.f.undo();
        }
        call(&d, json!({"op": "reset", "ids": [c[0]]}));
        let off = apart(&d.out(&format!("r{i}"))[0].0, &was[0].0);
        if off > 0.004 { bad.push(format!("reset {v}: {off:.3}")) }
        d.f.undo();
        d.f.undo();
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The white balance of a set goes back as well: to the one that it came in with.
#[test]
fn a_set_of_camera_raw_goes_back() {
    let d = desk("set-raws");
    let c = raws(&d, 2, 1);
    call(&d, json!({"op": "group", "album": "A"}));
    let was = d.out("was");
    edit(&d, &c[0], json!({"white_balance": "shade"}));
    assert!(apart(&d.out("shade")[1].0, &was[1].0) > 0.02);
    let b = before(&d, &c[0]);
    call(&d, json!({"op": "reset", "ids": [c[0]]}));
    for (i, (a, b)) in d.out("now").iter().zip(&was).enumerate() {
        assert!(apart(&a.0, &b.0) < 0.004, "photo {i}: {}", apart(&a.0, &b.0))
    }
    d.f.app.engine.doc.edit("before", "", |p| { *p = b.clone(); Ok(()) }).unwrap();
    assert!(apart(&d.out("before")[0].0, &was[0].0) < 0.004, "before");
}
/// Repairs are of one photo: in a set too. They go along when they are asked for, and go back by their name.
#[test]
fn repairs_are_of_one_photo_in_a_set_too() {
    let d = desk("set-spots");
    let c = d.album(&[burst(2), vec![Taken { at: 500, scene: 1, ..USUAL }]].concat());
    set(&d, &c[..2]);
    let spot = |clip: &str, at: [f64; 2]| call(&d, json!({"op": "repair", "ids": [clip], "how": "clone", "points": [at], "source": [0.8, 0.2], "radius": 0.05}));
    spot(&c[0], [0.4, 0.5]);
    spot(&c[1], [0.2, 0.5]);
    spot(&c[1], [0.3, 0.5]);
    edit(&d, &c[2], json!({"grain": 40, "exposure": 0.3}));
    let of = || [spots(&d, &c[0]), spots(&d, &c[1]), spots(&d, &c[2])];
    call(&d, json!({"op": "paste", "ids": [c[0]], "from": c[2]}));
    assert_eq!(of(), [1, 2, 0], "they stay when others' settings come");
    d.f.undo();
    call(&d, json!({"op": "reset", "ids": [c[0]], "what": ["effects"]}));
    assert_eq!(of(), [1, 2, 0], "they are no effects");
    d.f.undo();
    call(&d, json!({"op": "reset", "ids": [c[0]], "what": ["repair"]}));
    assert_eq!(of(), [0, 2, 0], "they go back by their name, in the photo that was named");
    d.f.undo();
    call(&d, json!({"op": "paste", "ids": [c[0]], "from": c[1], "what": ["repair"]}));
    assert_eq!(of(), [2, 2, 0], "they go along when they are asked for");
    d.f.undo();
    let was = d.out("was");
    call(&d, json!({"op": "reset", "ids": [c[0]]}));
    assert_eq!(of(), [0, 2, 0], "everything");
    d.f.undo();
    assert!(d.out("now").iter().zip(&was).all(|(a, b)| apart(&a.0, &b.0) == 0.0), "one step");
}
/// What was painted is there in the photo that it is pasted onto, and goes back with the rest; also in a set.
#[test]
fn what_is_painted_goes_along() {
    let d = desk("set-brush");
    let c = d.album(&[burst(1), vec![Taken { at: 500, ..burst(1)[0] }, Taken { at: 1000, ..burst(1)[0] }, Taken { at: 1001, ..burst(1)[0] }]].concat());
    let was = d.out("was");
    let paint = || call(&d, json!({"op": "mask", "ids": [c[0]], "part": "brush", "points": [[0.2, 0.3], [0.5, 0.3]], "radius": 0.1, "values": {"exposure": -2}}));
    paint();
    let one = d.out("one");
    assert!(apart(&one[0].0, &was[0].0) > 0.1);
    call(&d, json!({"op": "paste", "ids": [c[1]], "from": c[0]}));
    let two = d.out("two");
    let off = apart(&two[1].0, &one[0].0);
    // onto one photo of a set: it is there in that one
    set(&d, &c[2..]);
    call(&d, json!({"op": "paste", "ids": [c[2]], "from": c[0]}));
    let three = d.out("three");
    let set_off = [apart(&three[2].0, &one[0].0), apart(&three[3].0, &was[3].0)];
    call(&d, json!({"op": "reset", "ids": [c[2]]}));
    let gone = apart(&d.out("gone")[2].0, &was[2].0);
    println!("{off} {set_off:?} {gone}");
    assert!(off < 0.004, "pasted it is not there: {off}");
    assert!(set_off[0] < 0.004 && set_off[1] < 0.004, "onto a photo of a set: {set_off:?}");
    assert!(gone < 0.004, "it does not go back: {gone}");
}
/// Each setting goes with the tab that it stands in.
#[test]
fn settings_go_with_their_tab() {
    let d = desk("set-tabs");
    let c = d.album(&[burst(1), vec![Taken { at: 500, ..burst(1)[0] }]].concat());
    let was = d.out("was");
    let mut bad = vec![];
    for (i, (with, without, v)) in [("color", "effects", json!({"black_and_white": 100})), ("detail", "effects", json!({"clarity": 80})), ("detail", "effects", json!({"dehaze": 60})), ("color", "masks", json!({"look": "clean_cinema"})), ("lens", "color", json!({"distortion": 60}))].into_iter().enumerate() {
        edit(&d, &c[0], v.clone());
        for (what, goes) in [(with, true), (without, false)] {
            call(&d, json!({"op": "paste", "ids": [c[1]], "from": c[0], "what": [what]}));
            let o = d.out(&format!("{i}{what}"));
            let off = if goes { apart(&o[0].0, &o[1].0) } else { apart(&o[1].0, &was[1].0) };
            if off > 0.004 { bad.push(format!("{v} {what} {goes}: {off:.3}")) }
            d.f.undo();
        }
        d.f.undo();
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A point colour goes along with the colours, into the photo and into its set.
#[test]
fn a_point_colour_goes_along() {
    let d = desk("set-point");
    let one = burst(1)[0];
    let c = d.album(&[one, Taken { at: 500, ..one }, Taken { at: 1000, ..one }, Taken { at: 1001, ..one }]);
    set(&d, &c[2..]);
    let was = d.out("was");
    call(&d, json!({"op": "point", "ids": [c[0]], "xy": [0.4, 0.5], "saturation": -100}));
    edit(&d, &c[0], json!({"exposure": 0.2}));
    let want = d.out("want");
    assert!(apart(&want[0].0, &was[0].0) > 0.02);
    call(&d, json!({"op": "paste", "ids": [c[1], c[2]], "from": c[0]}));
    let now = d.out("now");
    let off = [1, 2, 3].map(|i| apart(&now[i].0, &want[0].0));
    assert!(off.iter().all(|o| *o < 0.004), "{off:?}");
    // once is enough
    call(&d, json!({"op": "paste", "ids": [c[1], c[2]], "from": c[0]}));
    let now = d.out("again");
    let off = [1, 2, 3].map(|i| apart(&now[i].0, &want[0].0));
    assert!(off.iter().all(|o| *o < 0.004), "pasted twice: {off:?}");
}
/// Turned on its side, whichever way and wherever from: mirrored before, in a set, on the Media page, and back again.
#[test]
fn everything_turns_with_a_photo() {
    let d = desk("set-turn");
    let c = d.album(&burst(2));
    let things = |clip: &str, alone: bool| {
        call(&d, json!({"op": "repair", "ids": [clip], "how": "clone", "points": [[0.25, 0.5]], "source": [0.8, 0.2], "radius": 0.06}));
        call(&d, json!({"op": "mask", "ids": [clip], "part": "brush", "points": [[0.2, 0.2], [0.5, 0.2]], "radius": 0.06, "values": {"exposure": -2}}));
        call(&d, json!({"op": "mask", "ids": [clip], "part": "linear", "points": [[0.5, 0.95], [0.6, 0.6]], "values": {"exposure": -1}, "alone": alone}));
        call(&d, json!({"op": "mask", "ids": [clip], "part": "radial", "points": [[0.75, 0.4], [0.9, 0.5]], "values": {"exposure": 1}, "alone": alone}));
    };
    let mut bad = vec![];
    // mirrored, then turned: it turns as it is seen
    edit(&d, &c[0], json!({"flip_h": true}));
    edit(&d, &c[0], json!({"turn": 90}));
    let plain = d.out("plain");
    d.f.undo();
    let was = d.out("was");
    // (how a mirrored photo turns is as it is: the things on it have to lie on the same of it)
    let way = |i: &Image, b: &Image| [back(i), back(&back(&back(i)))].into_iter().map(|x| apart(&x, b)).fold(1.0f32, f32::min);
    assert!(way(&plain[0].0, &was[0].0) < 0.004, "{}", way(&plain[0].0, &was[0].0));
    things(&c[0], true);
    let a = d.out("a");
    edit(&d, &c[0], json!({"turn": 90}));
    let b = d.out("b");
    let off = way(&b[0].0, &a[0].0);
    if off > 0.04 { bad.push(format!("mirrored: {off:.3}")) }
    // all the way round
    for t in [180, 270, 0] {
        edit(&d, &c[0], json!({"turn": t}));
    }
    let off = apart(&d.out("round")[0].0, &a[0].0);
    if off > 0.004 { bad.push(format!("all the way round: {off:.3}")) }
    // where the file is turned for all of the project
    let m = d.f.app.project().media.values().find(|m| m.name == "DSC_0001.jpg").unwrap().id;
    things(&c[1], true);
    let a = d.out("c");
    d.f.call("param_set", json!({"targets": [format!("media:{m}")], "values": {"rotation": "90"}}));
    let off = apart(&back(&d.out("d")[1].0), &a[1].0);
    if off > 0.04 { bad.push(format!("turned as media: {off:.3}")) }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A whole set that is turned takes its gradients and ellipses along.
#[test]
fn a_set_turns_with_its_parts() {
    let d = desk("set-turns");
    let c = d.album(&burst(2));
    set(&d, &c);
    call(&d, json!({"op": "mask", "ids": [c[0]], "part": "linear", "points": [[0.2, 0.5], [0.6, 0.6]], "values": {"exposure": -2}}));
    call(&d, json!({"op": "mask", "ids": [c[0]], "part": "radial", "points": [[0.75, 0.4], [0.9, 0.5]], "values": {"exposure": 1}}));
    let a = d.out("a");
    call(&d, json!({"op": "edit", "ids": c, "values": {"turn": 90}}));
    let b = d.out("b");
    let off = [0, 1].map(|i| apart(&back(&b[i].0), &a[i].0));
    assert!(off.iter().all(|o| *o < 0.04), "{off:?}");
}
/// What is made of one view keeps what was done to it: the same places are there.
#[test]
fn a_photo_without_its_noise_keeps_its_repairs() {
    let d = desk("set-nr");
    let c = raws(&d, 1, 500);
    call(&d, json!({"op": "repair", "ids": [c[0]], "how": "clone", "points": [[0.25, 0.5]], "source": [0.8, 0.2], "radius": 0.06}));
    call(&d, json!({"op": "mask", "ids": [c[0]], "part": "brush", "points": [[0.2, 0.2], [0.5, 0.2]], "radius": 0.06, "values": {"exposure": -2}}));
    edit(&d, &c[0], json!({"look": "clean_cinema"}));
    let was = d.out("was");
    let o = call(&d, json!({"op": "denoise", "ids": [c[0]]}));
    let new = o["merged"][0]["clip"].as_str().unwrap();
    assert_eq!(spots(&d, new), 1);
    let now = d.out("now");
    let at = now.iter().map(|x| (x.1 - was[0].1).abs()).fold(0.0f32, f32::max);
    let small = |i: &Image| -> Vec<f32> { (0..150).map(|k| { let (x, y) = (k % 15 * 40, k / 15 * 40); (0..1600).map(|j| i.px[((y + j / 40) * i.w + x + j % 40) as usize][1]).sum::<f32>() / 1600.0 }).collect() };
    let (a, b) = (small(&now[0].0), small(&was[0].0));
    let off = a.iter().zip(&b).map(|(a, b)| (a - b).abs()).fold(0.0f32, f32::max);
    println!("{at} {off}");
    assert!(off < 0.05, "the brush and the look are there too: {off}");
}
/// Dust lies on the sensor: in a photo of the set that was turned on its side it is where the sensor had it.
#[test]
fn dust_is_found_in_a_photo_that_was_turned() {
    let d = desk("set-dust");
    let c = d.album(&burst(2));
    set(&d, &c);
    edit(&d, &c[1], json!({"turn": 90}));
    call(&d, json!({"op": "repair", "ids": [c[0]], "how": "dust", "points": [[0.3, 0.4]], "radius": 0.02}));
    let at = |clip: &str| call(&d, json!({"op": "get", "ids": [clip]}))["photos"][0]["repaired"][0]["at"].clone();
    assert_eq!(at(&c[0]), json!([0.3, 0.4]));
    assert_eq!(at(&c[1]), json!([0.6, 0.3]), "left of it is up there now");
    // turned back it goes along
    edit(&d, &c[1], json!({"turn": 0}));
    assert_eq!(at(&c[1]), json!([0.3, 0.4]));
}
/// What is found is found again: in the photo that a mask is pasted onto, in one that joins the set, and in one that was turned.
#[test]
fn what_is_found_is_found_again() {
    let d = desk("set-sky");
    // a sky that ends elsewhere in each
    let ends = |i: usize| 0.4 + 0.2 * i as f32;
    let ids: Vec<Value> = (0..3usize).map(|i| {
        let (w, h) = (600u32, 400u32);
        let px = (0..w * h).map(|k| {
            let (x, y) = (((k % w) as f32 + 0.5) / w as f32, ((k / w) as f32 + 0.5) / h as f32);
            let n = ((x * 91.7).sin() * (y * 73.1).cos() + (x * 37.0 + y * 211.0).sin() * 0.6) * 0.08;
            let s = y / ends(i);
            if s < 1.0 { [0.28 + 0.4 * s, 0.48 + 0.32 * s, 0.86 + 0.06 * s, 1.0] } else { [0.2 + n, 0.27 + n, 0.1 + n * 0.5, 1.0] }
        }).collect();
        let p = d.dir.join(format!("sky_{i}.png"));
        pn_media::save_image(&p, &Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
        d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone()
    }).collect();
    let o = call(&d, json!({"op": "album", "name": "A", "ids": ids}));
    let c: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    let was = d.out("was");
    call(&d, json!({"op": "mask", "ids": [c[0]], "part": "sky", "values": {"exposure": -1.0}}));
    let mut bad = vec![];
    let mut check = |what: &str, i: usize, a: &Image, b: &Image| {
        let moved = |y: f32| { let k = ((y * a.h as f32) as u32 * a.w + a.w / 3) as usize; (a.px[k][2] - b.px[k][2]).abs() };
        let (sky, ground) = (moved(ends(i) - 0.06), moved(ends(i) + 0.06));
        println!("{what}: {sky} {ground}");
        if sky < 0.1 || ground > 0.03 { bad.push(format!("{what}: {sky:.3} {ground:.3}")) }
    };
    check("found", 0, &was[0].0, &d.out("one")[0].0);
    call(&d, json!({"op": "paste", "ids": [c[1]], "from": c[0]}));
    check("pasted", 1, &was[1].0, &d.out("two")[1].0);
    d.f.undo();
    edit(&d, &c[0], json!({"turn": 90}));
    check("turned", 0, &was[0].0, &back(&d.out("three")[0].0));
    d.f.undo();
    // a set that has a sky, and one more photo
    d.f.call("photo", json!({"op": "reset", "ids": [c[0]]}));
    let o = d.f.call("grade_group", json!({"op": "add", "clips": c[..2], "timeline": "A"}));
    call(&d, json!({"op": "mask", "ids": [c[0]], "part": "sky", "values": {"exposure": -1.0}}));
    let g = d.f.app.project().groups.first().unwrap().id;
    println!("{o}");
    d.f.call("grade_group", json!({"op": "add", "clips": [c[2]], "group": format!("group:{g}"), "timeline": "A"}));
    check("joined", 2, &was[2].0, &d.out("four")[2].0);
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What was set upright stays so when the photo is turned on its side.
#[test]
fn perspective_turns_with_a_photo() {
    let d = desk("set-tilt");
    // (a board: every edge that is elsewhere is seen)
    let c = d.album(&[Taken { scene: 1, light: 2.0, ..USUAL }]);
    let mut bad = vec![];
    for (i, v) in [json!({"vertical": 14}), json!({"horizontal": -14}), json!({"vertical": 10, "straighten": 4, "flip_h": true})].into_iter().enumerate() {
        edit(&d, &c[0], v.clone());
        let a = &d.out(&format!("a{i}"))[0].0;
        edit(&d, &c[0], json!({"turn": if v.get("flip_h").is_some() { 270 } else { 90 }}));
        let b = back(&d.out(&format!("b{i}"))[0].0);
        // (in its frame it is smaller now, so that it is not to the pixel)
        let at = |i: &Image, x: f32, y: f32| i.px[((y * i.h as f32) as u32 * i.w + (x * i.w as f32) as u32) as usize][0];
        let n = 40;
        let off = (0..n * n).map(|k| { let (x, y) = (((k % n) as f32 + 0.5) / n as f32, ((k / n) as f32 + 0.5) / n as f32); ((at(a, x, y) - at(&b, x, y)).abs() > 0.1) as u32 }).sum::<u32>() as f32 / (n * n) as f32;
        println!("{v}: {}x{} {}x{} {off}", a.w, a.h, b.w, b.h);
        // (with the perspective that it had before it is a third and more)
        if off > 0.24 { bad.push(format!("{v}: {off:.3}")) }
        d.f.undo();
        d.f.undo();
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What the camera showed in black and white came in so: it goes back to that, and was that before.
#[test]
fn black_and_white_comes_back() {
    use half::f16;
    let d = desk("set-grey");
    let (w, h) = (600usize, 400usize);
    let see = |i: usize| light(&Taken { scene: 1, ..USUAL }, (i % w) as f32 / w as f32, (i / w) as f32 / h as f32).map(|v| v * 1.5 + 0.02);
    let px: Vec<[f16; 3]> = (0..w * h).map(|i| see(i).map(f16::from_f32)).collect();
    let grey = (0..w * h).map(|i| { let c = see(i); let v = pn_color::Transfer::Srgb.encode((0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]) as f64) as f32; [v, v, v, 1.0] }).collect();
    let says = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("iso", "800"), ("aperture", "f/2.8"), ("shutter", "1/250"), ("date", "2026:05:04 10:00:00")].map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
    let dng = pn_media::Dng { says, preview: Some(Image { w: w as u32, h: h as u32, px: grey, color_space: "srgb".into() }), ..Default::default() };
    let f = d.dir.join("BW.dng");
    std::fs::write(&f, pn_media::dng(&pn_media::Light { w, h, px, full: 1.0, kelvin: 5500.0, tint: 0.0 }, &dng).unwrap()).unwrap();
    let m = d.f.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let o = call(&d, json!({"op": "album", "plain": true, "name": "A", "ids": [m]}));
    let c = o["added"][0]["clip"].as_str().unwrap().to_string();
    let o = call(&d, json!({"op": "auto", "ids": [c]}));
    assert!(o["developed"][0]["note"].as_str().is_some_and(|n| n.contains("black and white")), "{o}");
    let colour = |i: &Image| i.px.iter().map(|p| (p[0] - p[2]).abs()).fold(0.0f32, f32::max);
    let was = d.out("was");
    assert!(colour(&was[0].0) < 0.01, "{}", colour(&was[0].0));
    edit(&d, &c, json!({"black_and_white": 0, "exposure": 0.5}));
    assert!(colour(&d.out("colours")[0].0) > 0.05);
    let b = before(&d, &c);
    call(&d, json!({"op": "reset", "ids": [c]}));
    assert!(apart(&d.out("now")[0].0, &was[0].0) < 0.004);
    d.f.app.engine.doc.edit("before", "", |p| { *p = b.clone(); Ok(()) }).unwrap();
    assert!(apart(&d.out("before")[0].0, &was[0].0) < 0.004);
}
/// A saved grade, or that of another photo, lies over how camera RAW began, and what was painted in the photo stays.
#[test]
fn a_look_leaves_how_a_photo_began() {
    use half::f16;
    let d = desk("set-began");
    let (w, h) = (600usize, 400usize);
    let see = |i: usize| light(&Taken { scene: 1, ..USUAL }, (i % w) as f32 / w as f32, (i / w) as f32 / h as f32).map(|v| v * 0.6 + 0.02);
    // the camera made it much brighter
    let shown = (0..w * h).map(|i| { let c = see(i).map(|v| pn_color::Transfer::Srgb.encode((v * 2.5) as f64).min(1.0) as f32); [c[0], c[1], c[2], 1.0] }).collect();
    let dng = pn_media::Dng { preview: Some(Image { w: w as u32, h: h as u32, px: shown, color_space: "srgb".into() }), ..Default::default() };
    let f = d.dir.join("B.dng");
    std::fs::write(&f, pn_media::dng(&pn_media::Light { w, h, px: (0..w * h).map(|i| see(i).map(f16::from_f32)).collect(), full: 1.0, kelvin: 5500.0, tint: 0.0 }, &dng).unwrap()).unwrap();
    let raw = d.f.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let jpeg = d.photo("DSC_1.jpg", Taken { at: 900, ..USUAL });
    let o = call(&d, json!({"op": "album", "plain": true, "name": "A", "ids": [raw, jpeg]}));
    let c: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    let bare = d.out("bare");
    call(&d, json!({"op": "auto", "ids": [c[0]]}));
    let was = d.out("was");
    assert!(was[0].1 > bare[0].1 * 1.3, "it is as bright as the camera had it: {} {}", was[0].1, bare[0].1);
    edit(&d, &c[0], json!({"saturation": -50}));
    let want = d.out("want");
    call(&d, json!({"op": "mask", "ids": [c[0]], "part": "brush", "points": [[0.2, 0.3], [0.5, 0.3]], "radius": 0.1, "values": {"exposure": -2}}));
    let painted = d.out("painted");
    d.f.undo();
    d.f.undo();
    edit(&d, &c[1], json!({"saturation": -50}));
    let g = d.f.call("grade", json!({"op": "apply", "from": c[1], "clips": [c[0]], "timeline": "A"}));
    println!("{g}");
    let off = apart(&d.out("now")[0].0, &want[0].0);
    assert!(off < 0.004, "how it began is gone: {off}");
    d.f.undo();
    call(&d, json!({"op": "mask", "ids": [c[0]], "part": "brush", "points": [[0.2, 0.3], [0.5, 0.3]], "radius": 0.1, "values": {"exposure": -2}}));
    d.f.call("grade", json!({"op": "apply", "from": c[1], "clips": [c[0]], "timeline": "A"}));
    let off = apart(&d.out("over")[0].0, &painted[0].0);
    assert!(off < 0.004, "what was painted is gone: {off}");
}
/// A command has the numbers of the page: contrast and saturation from -100 to 700 (G-52a), for the whole photo and for a part of it. A number is what it says;
/// one that looks like a factor of earlier versions is told. What is outside of a range is refused and nothing is changed.
#[test]
fn a_command_has_the_numbers_of_the_page() {
    use pn_model::schemas;
    let d = desk("set-numbers");
    let c = d.album(&burst(1)).remove(0);
    let id = pn_commands::id_of(&json!(c)).unwrap();
    let node = |k: &str| {
        let p = d.f.app.project();
        let c = p.sequences.values().find_map(|s| s.clip(id)).unwrap().clone();
        let n = c.grade.as_ref().unwrap().nodes.iter().find(|n| n.label.is_empty()).unwrap().clone();
        n.params.f(schemas::node(), schemas::node().find(k).unwrap(), pn_base::Time::ZERO)
    };
    for (said, is) in [(60.0, 1.6), (-100.0, 0.0), (0.0, 1.0), (1.0, 1.01), (100.0, 2.0), (1.15, 1.0115), (0.8, 1.008), (700.0, 8.0)] {
        let o = edit(&d, &c, json!({"contrast": said, "saturation": said}));
        assert!((node("contrast") - is).abs() < 1e-4 && (node("saturation") - is).abs() < 1e-4, "{said}: {} {}", node("contrast"), node("saturation"));
        assert_eq!(o.to_string().contains("a factor of"), said == 1.15 || said == 0.8, "{o}");
    }
    edit(&d, &c, json!({"contrast": null, "exposure": 0.4}));
    assert_eq!((node("contrast"), node("exposure")), (1.0, 0.4f32));
    for v in [json!({"contrast": 701}), json!({"saturation": -101}), json!({"highlights": 150}), json!({"exposure": 40}), json!({"sharpening": 300}), json!({"dehaze": -120}), json!({"grain": -1}), json!({"sharpening_radius": 40}), json!({"red_hue": 120}), json!({"offset": [9, 0, 0, 0]})] {
        let mut all = v.clone();
        all["exposure"] = v.get("exposure").cloned().unwrap_or(json!(2.0));
        let e = d.f.no("photo", json!({"op": "edit", "ids": [c], "values": all}));
        assert!(e.contains("is outside of"), "{v}: {e}");
        assert_eq!(node("exposure"), 0.4f32, "{v}");
    }
    // a part of it
    let o = call(&d, json!({"op": "mask", "ids": [c], "part": "linear", "points": [[0.5, 0.2], [0.5, 0.6]], "values": {"contrast": 40, "exposure": -1}}));
    let n: pn_base::Id = o["mask"].as_str().unwrap().rsplit('/').next().unwrap().parse().unwrap();
    let p = d.f.app.project();
    let part = p.sequences.values().find_map(|s| s.clip(id)).unwrap().grade.as_ref().unwrap().nodes.iter().find(|x| x.id == n).unwrap().clone();
    assert!((part.params.f(schemas::node(), schemas::np::CONTRAST, pn_base::Time::ZERO) - 1.4).abs() < 1e-4);
    d.f.no("photo", json!({"op": "mask", "ids": [c], "part": "linear", "points": [[0.5, 0.2], [0.5, 0.6]], "values": {"contrast": 701}}));
}
/// An album that a command makes of camera RAW begins as the page has it: as bright as its camera showed it. `plain`: as it is in the file.
#[test]
fn an_album_made_by_a_command_begins_as_on_the_page() {
    let d = desk("set-begins");
    let f = d.dir.join("RAW.DNG");
    dng::write(&f, 600, 400, "2026:05:04 10:00:00", |x, y| light(&USUAL, x as f32 / 600.0, y as f32 / 400.0).map(|v| v as f64));
    let m = d.f.call("media_import", json!({"paths": [f]}))["imported"][0]["id"].clone();
    let began = |o: &Value| {
        let id = pn_commands::id_of(&o["added"][0]["clip"]).unwrap();
        let p = d.f.app.project();
        p.sequences.values().find_map(|s| s.clip(id)).unwrap().grade.iter().flat_map(|g| &g.nodes).any(|n| n.label == pn_engine::photos::CAMERA)
    };
    let o = call(&d, json!({"op": "album", "name": "P", "ids": [m], "plain": true}));
    assert!(!began(&o) && o["developed"].is_null(), "{o}");
    d.f.undo();
    let o = call(&d, json!({"op": "album", "name": "B", "ids": [m], "dry_run": true}));
    assert!(o["developed"].is_null(), "{o}");
    let o = call(&d, json!({"op": "album", "name": "A", "ids": [m]}));
    assert!(began(&o) && o["developed"].as_array().is_some_and(|v| v.len() == 1), "{o}");
    // what is there already is as it was developed
    edit(&d, o["added"][0]["clip"].as_str().unwrap(), json!({"exposure": 1}));
    let n = d.f.app.engine.doc.history().len();
    let o = call(&d, json!({"op": "album", "album": "A", "ids": [m]}));
    assert!(o["developed"].is_null() && d.f.app.engine.doc.history().len() <= n + 1, "{o}");
}
