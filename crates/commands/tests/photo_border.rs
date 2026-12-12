//! Borders of photos that are written: around the photo, which keeps its pixels; with what the camera says; in a shape.
mod cutting;
mod photos;
use photos::*;
use pn_media::Image;
use serde_json::{Value, json};
use std::path::Path;

fn written(d: &Desk, more: Value) -> Image {
    let mut a = json!({"op": "export", "album": "A", "folder": d.dir.join("out"), "format": "png", "space": "srgb", "overwrite": true});
    more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
    let o = d.f.call("photo", a);
    let i = pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap();
    assert_eq!(o["photos"][0]["size"], json!([i.w, i.h]));
    i
}
fn dark(i: &Image, x: std::ops::Range<u32>, y: std::ops::Range<u32>) -> usize {
    y.flat_map(|y| x.clone().map(move |x| (x, y))).filter(|(x, y)| i.px[(y * i.w + x) as usize][1] < 0.5).count()
}
#[test]
fn a_photo_is_written_with_a_border() {
    let d = desk("border");
    d.album(&[USUAL]);
    let plain = written(&d, json!({}));
    let (w, h) = (plain.w, plain.h);
    let s = w.min(h) as f64;
    // white all around, and the photo in it as it is without
    let i = written(&d, json!({"border": "white", "border_words": "none"}));
    let m = (s * 0.05).round() as u32;
    assert_eq!((i.w, i.h), ((w as f64 + s * 0.1).round() as u32, (h as f64 + s * 0.1).round() as u32));
    assert!([(0, 0), (i.w - 1, 0), (0, i.h - 1), (i.w - 1, i.h - 1), (i.w / 2, 1)].iter().all(|(x, y)| i.px[(y * i.w + x) as usize][..3] == [1.0; 3]));
    let apart = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).map(|(x, y)| (0..3).map(|c| (i.px[((y + m) * i.w + x + m) as usize][c] - plain.px[(y * w + x) as usize][c]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    assert!(apart < 1e-4, "{apart}");
    // black
    let i = written(&d, json!({"border": "black", "border_words": "none"}));
    assert_eq!(i.px[0][..3], [0.0; 3]);
    // a strip has words on both sides, on white
    let i = written(&d, json!({"border": "strip", "border_words": "POUNCE|below|RIGHT|side"}));
    assert_eq!(i.w, w);
    assert!(i.h > h);
    let (l, r) = (dark(&i, 0..w / 3, h + 1..i.h), dark(&i, w * 2 / 3..w, h + 1..i.h));
    assert!(l > 20 && r > 20 && dark(&i, w * 2 / 5..w * 3 / 5, h + 1..i.h) == 0, "{l} {r}");
    // a shape, and nothing of the photo is lost
    for (shape, r) in [("1:1", 1.0), ("9:16", 0.5625), ("16:9", 1.7778)] {
        let i = written(&d, json!({"border_shape": shape}));
        assert!((i.w as f64 / i.h as f64 - r).abs() < 0.01 && i.w >= w && i.h >= h, "{shape} {}x{}", i.w, i.h);
        assert_eq!(i.px[0][..3], [1.0; 3]);
    }
    // of the photo itself: no edge of it is white or black
    let i = written(&d, json!({"border": "blur"}));
    assert!(i.px[0][..3].iter().all(|v| *v > 0.02 && *v < 0.8), "{:?}", i.px[0]);
    // how large the file is counts with its border
    for k in ["strip", "strip_dark", "white", "black", "blur", "instant"] {
        for shape in ["", "3:4"] {
            let mut v = json!({"border": k, "within": {"long": 300}});
            if !shape.is_empty() {
                v["border_shape"] = json!(shape)
            }
            let i = written(&d, v);
            assert_eq!(i.w.max(i.h), 300, "{k} {shape}");
        }
    }
    // every format
    for f in ["jpeg", "tiff", "exr", "png8"] {
        let o = d.f.call("photo", json!({"op": "export", "album": "A", "folder": d.dir.join("formats"), "format": f, "border": "white", "overwrite": true}));
        assert_eq!(o["photos"][0]["size"][0], json!((w as f64 + s * 0.1).round() as u32), "{f}");
    }
    for (v, words) in [(json!({"border": "gold"}), "strip"), (json!({"border": "white", "border_shape": "wide"}), "16:9"), (json!({"border": "white", "border_words": "{nope}"}), "{camera}")] {
        let mut a = json!({"op": "export", "album": "A", "folder": d.dir.join("no")});
        v.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        let e = d.f.no("photo", a);
        assert!(e.contains(words), "{e}");
    }
    // it is looked at first, and nothing is written
    let o = d.f.call("photo", json!({"op": "export_look", "album": "A", "border": "white", "border_shape": "4:5", "within": {"long": 200}}));
    assert_eq!(o["size"], json!([160, 200]));
    // the preset that comes with Pounce; a job of the queue keeps it
    let o = d.f.call("photo", json!({"op": "export", "album": "A", "folder": d.dir.join("preset"), "presets": ["border"]}));
    assert!(o["photos"][0]["path"].as_str().unwrap().ends_with(".jpg"), "{o}");
    d.f.call("photo", json!({"op": "export_save", "preset": "Mine", "values": {"border": "instant", "border_shape": "1:1", "border_words": "{title}"}}));
}
/// To look at: BORDER_PICTURES=folder, of the photographs of media/photos.
#[test]
fn pictures_of_borders() {
    let Some(to) = std::env::var_os("BORDER_PICTURES") else { return };
    let d = desk("border-pictures");
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../../../media/photos");
    let o = d.f.call("media_import", json!({"paths": [from.join("6885.nef"), from.join("6232.arw"), from.join("6123.raf")]}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    d.f.call("photo", json!({"op": "album", "name": "P", "ids": ids}));
    for k in ["strip", "strip_dark", "white", "black", "blur", "instant"] {
        d.f.call("photo", json!({"op": "export", "album": "P", "folder": Path::new(&to), "name": format!("{{name}}_{k}"), "border": k, "within": {"long": 1000}, "overwrite": true, "space": "srgb"}));
    }
    d.f.call("photo", json!({"op": "export", "album": "P", "folder": Path::new(&to), "name": "{name}_blur916", "border": "blur", "border_shape": "9:16", "within": {"long": 1000}, "overwrite": true, "space": "srgb"}));
    let o = d.f.call("media_import", json!({"paths": (["4264.dng", "5283.orf", "6404.cr3", "7823.dng", "6235.arw", "6887.nef"].map(|n| from.join(n)))}));
    let more: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    d.f.call("photo", json!({"op": "album", "album": "P", "ids": more}));
    for (n, shape) in [(9, "3:4"), (5, "1:1"), (4, "9:16"), (9, "free"), (7, "16:9")] {
        let all: Vec<&str> = ids.iter().chain(&more).take(n).copied().collect();
        d.f.call("photo", json!({"op": "collage", "ids": all, "path": Path::new(&to).join(format!("collage_{n}_{}.jpg", shape.replace(':', "x"))), "shape": shape, "within": {"long": 1000}, "overwrite": true}));
    }
    d.f.call("photo", json!({"op": "export", "album": "P", "folder": Path::new(&to), "name": "{name}_white45", "border": "white", "border_shape": "4:5", "within": {"long": 1000}, "overwrite": true, "space": "srgb"}));
}

/// Several photos in one picture: in its shape, in their order, whole where they fit.
#[test]
fn photos_become_one_picture() {
    let d = desk("collage");
    let clips = d.album(&[USUAL, Taken { at: 60, scene: 1, ..USUAL }, Taken { at: 120, scene: 2, ..USUAL }]);
    let to = d.dir.join("c.png");
    let go = |more: Value| {
        let mut a = json!({"op": "collage", "ids": clips, "path": to, "overwrite": true, "within": {"long": 800}});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        let o = d.f.call("photo", a);
        let i = pn_media::load_image(&to).unwrap();
        assert_eq!(o["size"], json!([i.w, i.h]));
        (o, i)
    };
    let (o, i) = go(json!({}));
    assert!((i.w, i.h) == (600, 800) && o["photos"] == 3 && o["cut_off"].as_f64().unwrap() < 0.4, "{o}");
    assert_eq!(i.px[0][..3], [1.0; 3], "a gap around");
    let (_, i) = go(json!({"background": "black", "shape": "1:1", "round": 5}));
    assert!(i.w == i.h && i.px[0][..3] == [0.0; 3]);
    // below one another: each whole, the first on top; nothing between them
    let (o, i) = go(json!({"shape": "long", "gap": 0}));
    assert!((i.w, i.h) == (400, 800) && o["cut_off"] == 0.0, "{o}");
    let plain = pn_media::load_image(Path::new(d.f.call("photo", json!({"op": "export", "ids": [clips[0]], "folder": d.dir.join("one"), "format": "png", "space": "srgb", "within": {"long": 400}}))["photos"][0]["path"].as_str().unwrap())).unwrap();
    let apart = (20..240u32).flat_map(|y| (20..380u32).map(move |x| (x, y))).map(|(x, y)| (0..3).map(|c| (i.px[(y * 400 + x) as usize][c] - plain.px[(y * 400 + x) as usize][c]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
    assert!(apart < 0.35, "{apart}");
    let mean = |i: &Image, y: std::ops::Range<u32>| (0..3).map(|c| y.clone().flat_map(|y| (0..i.w).map(move |x| (x, y))).map(|(x, y)| i.px[(y * i.w + x) as usize][c]).sum::<f32>() / (y.len() as u32 * i.w) as f32).collect::<Vec<_>>();
    let (a, b) = (mean(&i, 10..250), mean(&plain, 10..250));
    assert!(a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 0.01), "{a:?} {b:?}");
    // a grid
    let (_, i) = go(json!({"shape": "free", "columns": 3, "gap": 0}));
    assert_eq!((i.w, i.h), (800, 267));
    for (v, words) in [(json!({"shape": "wide"}), "9:16"), (json!({"within": {"long": 4}}), "16384"), (json!({"overwrite": false}), "overwrite")] {
        let mut a = json!({"op": "collage", "ids": clips, "path": to, "overwrite": true});
        v.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        let e = d.f.no("photo", a);
        assert!(e.contains(words), "{e}");
    }
}
/// Nine pictures that are the middle of the photo when they lie side by side.
#[test]
fn a_photo_is_cut_into_pieces() {
    let d = desk("tiles");
    d.album(&[USUAL]);
    let whole = written(&d, json!({}));
    let to = d.dir.join("tiles");
    std::fs::create_dir_all(&to).unwrap();
    let o = d.f.call("photo", json!({"op": "tiles", "album": "A", "folder": to, "quality": 1.0}));
    let files: Vec<&str> = o["photos"][0]["files"].as_array().unwrap().iter().map(|f| f.as_str().unwrap()).collect();
    assert_eq!((files.len(), o["columns"].as_u64(), o["rows"].as_u64()), (9, Some(3), Some(3)), "{o}");
    let side = whole.w.min(whole.h) / 3;
    let left = ((whole.w - side * 3) as f64 / 2.0).round() as u32;
    let top = ((whole.h - side * 3) as f64 / 2.0).round() as u32;
    for (n, f) in files.iter().enumerate() {
        assert!(f.ends_with(&format!("_{}.jpg", n + 1)), "{f}");
        let i = pn_media::load_image(Path::new(f)).unwrap();
        assert_eq!((i.w, i.h), (side, side));
        let (x, y) = (left + n as u32 % 3 * side, top + n as u32 / 3 * side);
        let apart = (0..side).step_by(3).flat_map(|v| (0..side).step_by(3).map(move |u| (u, v))).map(|(u, v)| (0..3).map(|k| (i.px[(v * side + u) as usize][k] - whole.px[((y + v) * whole.w + x + u) as usize][k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max);
        assert!(apart < 0.12, "{n}: {apart}");
    }
    // what is there stays; other numbers, another shape, smaller
    let e = d.f.no("photo", json!({"op": "tiles", "album": "A", "folder": to}));
    assert!(e.contains("_1.jpg"), "{e}");
    let o = d.f.call("photo", json!({"op": "tiles", "album": "A", "folder": to, "columns": 3, "rows": 1, "shape": "4:5", "within": {"long": 240}, "overwrite": true}));
    assert_eq!((o["photos"][0]["files"].as_array().unwrap().len(), &o["photos"][0]["size"]), (3, &json!([80, 100])), "{o}");
    for (a, words) in [(json!({"columns": 1, "rows": 1}), "from 2 to 36"), (json!({"shape": "long"}), "that of a piece")] {
        let mut v = json!({"op": "tiles", "album": "A", "folder": to, "overwrite": true});
        a.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        let e = d.f.no("photo", v);
        assert!(e.contains(words), "{e}");
    }
}
/// A gallery for the web: a page, the photos large and small, numbered, with their words made harmless; nothing of a rehearsal is written, nothing is overwritten unasked.
#[test]
fn a_gallery_for_the_web() {
    let d = desk("gallery");
    let ids = d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }, Taken { at: 9, scene: 2, ..USUAL }]);
    d.f.call("photo", json!({"op": "tag", "ids": [ids[0]], "title": "<Tom & \"Jerry\">"}));
    let to = d.dir.join("web");
    let o = d.f.call("photo", json!({"op": "gallery", "album": "A", "folder": to, "dry_run": true}));
    assert_eq!(o["dry_run"], true, "{o}");
    assert!(!to.exists(), "a rehearsal writes nothing");
    let o = d.f.call("photo", json!({"op": "gallery", "album": "A", "folder": to, "title": "Paris & more", "info": true, "within": {"long": 640}}));
    println!("{o}");
    let page = std::fs::read_to_string(to.join("index.html")).unwrap();
    for n in ["001", "002", "003"] {
        assert!(to.join("large").join(format!("{n}.jpg")).is_file() && to.join("small").join(format!("{n}.jpg")).is_file(), "{n}");
        assert!(page.contains(&format!("href=\"large/{n}.jpg\"")), "{n}");
    }
    assert!(page.contains("<title>Paris &amp; more</title>") && page.contains("&lt;Tom &amp; &quot;Jerry&quot;&gt;") && !page.contains("<Tom"), "{page}");
    assert!(page.contains("Nikon Zf") || page.contains("ISO"), "how it was taken: {page}");
    assert!(!page.contains("http://") && !page.contains("https://"), "it fetches nothing");
    let big = pn_media::load_image(&to.join("large/001.jpg")).unwrap();
    assert_eq!(big.w.max(big.h), 600, "no larger than the photo is");
    let small = pn_media::load_image(&to.join("small/001.jpg")).unwrap();
    assert!(small.w.max(small.h) <= 480);
    // (nothing of the camera, nor of where)
    let bytes = std::fs::read(to.join("large/001.jpg")).unwrap();
    assert!(!bytes.windows(5).any(|w| w == b"NIKON") && !bytes.windows(3).any(|w| w == b"GPS"), "the picture says nothing of how and where");
    assert!(d.f.no("photo", json!({"op": "gallery", "album": "A", "folder": to})).contains("index.html"));
    assert!(d.f.no("photo", json!({"op": "gallery", "album": "A", "folder": to, "overwrite": true, "captions": "all"})).contains("title, name, none"));
    d.f.call("photo", json!({"op": "gallery", "album": "A", "folder": to, "overwrite": true, "captions": "none", "dark": false}));
    let page = std::fs::read_to_string(to.join("index.html")).unwrap();
    assert!(!page.contains("<figcaption>") && page.contains("--bg:#fafafa"));
}
