//! A photo has one edit, the same in all albums: sets, crops and masks too, whichever album it is changed in and however it came there. Second copies go their own way.
//! Camera RAW and the picture beside it are one photo.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_media::Image;
use serde_json::{Value, json};

fn apart(a: &Image, b: &Image) -> f32 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
/// The photos of an album as they are written.
fn out(d: &Desk, album: &str, name: &str) -> Vec<Image> {
    let o = d.f.call("photo", json!({"op": "export", "album": album, "folder": d.dir.join(name), "format": "png", "space": "srgb", "metadata": "none"}));
    o["photos"].as_array().unwrap().iter().map(|p| pn_media::load_image(std::path::Path::new(p["path"].as_str().unwrap())).unwrap()).collect()
}
fn clips(o: &Value) -> Vec<String> {
    o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect()
}
#[test]
fn what_is_done_in_one_album_is_done_in_all() {
    let d = desk("one");
    let a = d.album(&[USUAL, Taken { at: 1, moved: 0.02, ..USUAL }, Taken { at: 500, scene: 1, ..USUAL }, Taken { at: 900, scene: 2, ..USUAL }]);
    let l = d.f.call("photo", json!({"op": "list", "album": "A"}));
    let m: Vec<&str> = l["photos"].as_array().unwrap().iter().map(|p| p["media"].as_str().unwrap()).collect();
    let b = clips(&d.f.call("photo", json!({"op": "album", "name": "B", "ids": m})));
    let same = |name: &str| {
        let (x, y) = (out(&d, "A", &format!("{name}-a")), out(&d, "B", &format!("{name}-b")));
        assert!(x.iter().zip(&y).all(|(x, y)| apart(x, y) < 0.0005), "{name}: {:?}", x.iter().zip(&y).map(|(x, y)| apart(x, y)).collect::<Vec<_>>());
        x
    };
    let was = same("was");
    d.f.call("photo", json!({"op": "edit", "ids": [b[2]], "values": {"exposure": 0.8, "crop": [0.1, 0.2, 0.5, 0.6], "vignette": -40}}));
    d.f.call("photo", json!({"op": "edit", "ids": [a[3]], "values": {"straighten": 4, "saturation": -100}}));
    let now = same("edited");
    assert!((now[2].w, now[2].h) == (300, 240) && now[3].px.iter().all(|p| (p[0] - p[2]).abs() < 0.02));
    // a set is one in all albums, and one change of it is a change everywhere
    d.f.call("photo", json!({"op": "group", "album": "B"}));
    let o = d.f.call("photo", json!({"op": "edit", "ids": [a[0]], "values": {"exposure": -1.0}}));
    assert_eq!(o["changed_with_their_group"].as_array().map(Vec::len), Some(1), "each photo once: {o}");
    let set = same("set");
    assert!(apart(&set[1], &was[1]) > 0.05);
    let found = d.f.call("photo", json!({"op": "list", "album": "A", "text": "set:2"}));
    assert_eq!(found["found"], json!(2));
    // rejected it is in one album; it goes out of it alone
    d.f.call("edit", json!({"op": "disable", "clips": [b[3]], "timeline": "B"}));
    assert_eq!((out(&d, "A", "kept").len(), out(&d, "B", "less").len()), (4, 3));
    // pasted from one album into another it is the same photo
    d.f.call("photo", json!({"op": "album", "name": "C"}));
    d.f.call("edit", json!({"op": "copy", "clips": [a[2]], "timeline": "A"}));
    d.f.call("edit", json!({"op": "paste", "timeline": "C", "at": 0}));
    d.f.call("photo", json!({"op": "edit", "ids": [a[2]], "values": {"exposure": -0.5}}));
    assert!(apart(&out(&d, "C", "c")[0], &out(&d, "A", "a")[2]) < 0.03);
}
#[test]
fn second_copies_go_their_own_way() {
    let d = desk("copy");
    let a = d.album(&[USUAL, Taken { at: 500, scene: 1, ..USUAL }]);
    let o = d.f.call("photo", json!({"op": "duplicate", "ids": [a[0]]}));
    let new = o["photos"][0]["clip"].as_str().unwrap().to_string();
    d.f.call("photo", json!({"op": "tag", "ids": [new], "rating": 5}));
    let l = d.f.call("photo", json!({"op": "list", "album": "A"}));
    assert_eq!(l["photos"].as_array().unwrap().iter().map(|p| p["rating"].as_i64().unwrap()).collect::<Vec<_>>(), [0, 5, 0], "its stars are its own");
    // a file has one sidecar
    let o = d.f.call("photo", json!({"op": "sidecar_write", "album": "A"}));
    assert_eq!((o["photos"].as_array().map(Vec::len), o["second_copies_without"].as_array().map(Vec::len)), (Some(2), Some(1)), "{o}");
    assert!(d.f.no("photo", json!({"op": "sidecar_write", "ids": [new]})).contains("second copies"));
    // so is one that was pasted beside the first
    d.f.call("edit", json!({"op": "copy", "clips": [a[1]], "timeline": "A"}));
    d.f.call("edit", json!({"op": "paste", "timeline": "A", "at": 100}));
    d.f.call("photo", json!({"op": "edit", "ids": [a[1]], "values": {"turn": 90}}));
    let v = out(&d, "A", "pasted");
    assert_eq!(v.iter().map(|i| i.w > i.h).collect::<Vec<_>>(), [true, true, false, true]);
}
/// What was painted is there in a second copy too, and in one that was pasted beside the first, and a set keeps it for both.
#[test]
fn second_copies_keep_what_was_painted() {
    let d = desk("painted");
    let a = d.album(&[USUAL, Taken { at: 1, moved: 0.02, ..USUAL }, Taken { at: 500, scene: 1, ..USUAL }]);
    let was = out(&d, "A", "was");
    d.f.call("photo", json!({"op": "mask", "ids": [a[2]], "part": "brush", "points": [[0.3, 0.5], [0.7, 0.5]], "radius": 0.2, "values": {"exposure": -2}}));
    d.f.call("photo", json!({"op": "duplicate", "ids": [a[2]]}));
    d.f.call("edit", json!({"op": "copy", "clips": [a[2]], "timeline": "A"}));
    d.f.call("edit", json!({"op": "paste", "timeline": "A", "at": 100}));
    let v = out(&d, "A", "now");
    assert!(v.len() == 5 && apart(&v[2], &was[2]) > 0.1);
    assert!(apart(&v[3], &v[2]) < 0.001 && apart(&v[4], &v[2]) < 0.001, "{} {}", apart(&v[3], &v[2]), apart(&v[4], &v[2]));
    // over a mask of a set: painted in one of its photos
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    let m = d.f.call("photo", json!({"op": "mask", "ids": [a[0]], "part": "radial", "points": [[0.5, 0.5], [0.6, 0.6]], "values": {"exposure": -2}}))["mask"].as_str().unwrap().to_string();
    d.f.call("photo", json!({"op": "mask", "ids": [a[0]], "mask": m, "part": "brush", "points": [[0.1, 0.2], [0.9, 0.2]], "radius": 0.1}));
    d.f.call("photo", json!({"op": "duplicate", "ids": [a[0]]}));
    let v = out(&d, "A", "set");
    assert!(apart(&v[0], &v[1]) < 0.001, "{}", apart(&v[0], &v[1]));
}
#[test]
fn a_raw_and_the_picture_beside_it_are_one() {
    let d = desk("pair");
    let raw = d.dir.join("DSC_0007.DNG");
    let t = Taken { at: 60, ..USUAL };
    dng::write(&raw, 600, 400, "2026:05:04 10:01:00", |x, y| light(&t, x as f32 / 600.0, y as f32 / 400.0).map(|v| v as f64));
    let o = d.f.call("media_import", json!({"paths": [raw]}));
    let raw = o["imported"][0]["id"].as_str().unwrap().to_string();
    let jpeg = d.photo("DSC_0007.jpg", t);
    let other = d.photo("DSC_0008.jpg", t);
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": [jpeg, raw, other]}));
    assert_eq!((o["photos"].as_u64(), &o["beside_their_raw"]), (Some(2), &json!([{"media": jpeg, "is": raw}])), "{o}");
    assert_eq!(o["added"][0]["media"], json!(raw));
    let o = d.f.call("photo", json!({"op": "album", "name": "B", "ids": [jpeg, raw], "apart": true}));
    assert_eq!(o["photos"].as_u64(), Some(2));
    // from a card both are copied, and the album has one photo
    let (card, t) = (d.dir.join("card"), Taken { at: 120, scene: 1, ..USUAL });
    std::fs::create_dir_all(&card).unwrap();
    let files = [card.join("DSC_0009.DNG"), card.join("DSC_0009.jpg")];
    dng::write(&files[0], 600, 400, "2026:05:04 10:02:00", |x, y| light(&t, x as f32 / 600.0, y as f32 / 400.0).map(|v| v as f64));
    let src = desk("pair card");
    src.photo("DSC_0009.jpg", t);
    std::fs::copy(src.dir.join("DSC_0009.jpg"), &files[1]).unwrap();
    let before = d.f.app.project().media.len();
    let o = d.f.call("photo", json!({"op": "ingest", "paths": files, "to": d.dir.join("copies"), "new_album": "C"}));
    assert_eq!((o["copied"].as_u64(), d.f.app.project().media.len() - before), (Some(2), 2), "{o}");
    let l = d.f.call("photo", json!({"op": "list", "album": "C"}));
    assert_eq!((l["found"].as_u64(), l["photos"][0]["name"].as_str()), (Some(1), Some("DSC_0009.DNG")), "{l}");
}

/// What lies over a photo, and its perspective, go by the frame of its album: a photo of another shape gives a new album no other one.
#[test]
fn effects_are_the_same_in_every_album() {
    let d = desk("shape");
    let a = d.album(&[USUAL]);
    let l = d.f.call("photo", json!({"op": "list", "album": "A"}));
    let m = l["photos"][0]["media"].clone();
    // (with the other one alone it would be a square)
    let up = d.dir.join("up.png");
    pn_media::save_image(&up, &Image { w: 400, h: 600, px: vec![[0.3, 0.4, 0.5, 1.0]; 240_000], color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
    let up = d.f.call("media_import", json!({"paths": [up]}))["imported"][0]["id"].clone();
    d.f.call("photo", json!({"op": "album", "name": "B", "ids": [m, up]}));
    let mut bad = vec![];
    for (i, v) in [json!({"vignette": -80}), json!({"vignette": 60}), json!({"clarity": 80}), json!({"texture": 80}), json!({"dehaze": 60}), json!({"sharpening": 100}), json!({"crop": [0.1, 0.2, 0.5, 0.6], "vignette": -80}), json!({"vertical": 12}), json!({"distortion": 60})].into_iter().enumerate() {
        d.f.call("photo", json!({"op": "edit", "ids": [a[0]], "values": v}));
        let (x, y) = (out(&d, "A", &format!("a{i}")), out(&d, "B", &format!("b{i}")));
        let off = if (x[0].w, x[0].h) == (y[0].w, y[0].h) { apart(&x[0], &y[0]) } else { 1.0 };
        println!("{v}: {off:.4} ({}x{}, {}x{})", x[0].w, x[0].h, y[0].w, y[0].h);
        if off > 0.0005 { bad.push(v.to_string()) }
        d.f.undo()
    }
    assert!(bad.is_empty(), "{bad:?}");
}
