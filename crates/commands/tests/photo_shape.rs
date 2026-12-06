//! A photo has one edit, the same in all albums: also in one whose frame has another shape.
mod cutting;
mod photos;
use photos::*;
use pn_media::Image;
use serde_json::{Value, json};
use std::path::Path;

/// How many pixels differ by more than that, and by how much the worst.
fn apart(a: &Image, b: &Image, most: f32) -> (usize, f32) {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let d: Vec<f32> = a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max)).collect();
    (d.iter().filter(|v| **v > most).count(), d.iter().copied().fold(0.0, f32::max))
}
#[test]
fn an_album_of_another_shape_shows_the_same_photo() {
    let d = desk("shape");
    let c = d.album(&[USUAL, Taken { at: 500, scene: 1, ..USUAL }]);
    let of = |o: &Value| o["media"].as_str().unwrap().to_string();
    let m: Vec<String> = d.f.call("photo", json!({"op": "list", "album": "A"}))["photos"].as_array().unwrap().iter().map(of).collect();
    d.f.call("photo", json!({"op": "album", "name": "B", "ids": m, "size": [1440, 2160]}));
    let one = |album: &str, what: &str| -> Image {
        let o = d.f.call("photo", json!({"op": "export", "album": album, "folder": d.dir.join(format!("{what}-{album}")), "format": "png", "space": "srgb", "metadata": "none"}));
        // (it is a job of the render queue: it is taken out again, so that the project and its history are as they were)
        d.f.undo();
        let p = o["photos"].as_array().unwrap().iter().find(|p| p["media"] == json!(m[1])).unwrap();
        pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap()
    };
    let mut bad = vec![];
    // (turned in space, a few pixels at the corners of a chessboard are cut another way)
    for (what, v, most, few) in [
        ("exposure", json!({"exposure": 0.5}), 0.01, 0),
        ("crop", json!({"crop": [0.1, 0.1, 0.5, 0.6]}), 0.01, 0),
        ("straighten", json!({"straighten": 5}), 0.01, 0),
        ("vignette", json!({"vignette": -50}), 0.01, 0),
        ("clarity", json!({"clarity": 80}), 0.01, 0),
        ("dehaze", json!({"dehaze": 60}), 0.01, 0),
        ("sharpening", json!({"sharpening": 80, "sharpening_radius": 3}), 0.01, 0),
        ("vertical", json!({"vertical": 10}), 0.01, 20),
        ("horizontal", json!({"horizontal": -10}), 0.01, 20),
        ("distortion", json!({"distortion": 20}), 0.01, 0),
    ] {
        d.f.call("photo", json!({"op": "edit", "ids": [c[1]], "values": v}));
        let (n, worst) = apart(&one("A", what), &one("B", what), most);
        println!("{what}: {n} pixels, the worst {worst:.3}");
        if n > few {
            bad.push(format!("{what}: {n} pixels, {worst:.2}"))
        }
        d.f.undo();
    }
    assert!(bad.is_empty(), "looks otherwise in the other album: {bad:?}");
}
/// What is removed at the rim of a photo leaves no black there: in an album of upright and lying photos that one is as wide as the frame, and not as high.
#[test]
fn what_is_removed_at_the_rim_leaves_no_black() {
    let d = desk("rim");
    let (w, h) = (3000u32, 2000u32);
    let ids: Vec<Value> = [(w, h), (h / 4, w / 4)].iter().enumerate().map(|(i, (w, h))| {
        let px = (0..w * h).map(|k| { let (x, y) = ((k % w) as f32, (k / w) as f32); let n = ((x * 0.31).sin() * (y * 0.23).cos() + (x * 0.011 + y * 0.017).sin()) * 0.02; [0.72 + n, 0.78 + n, 0.86 + n, 1.0] }).collect();
        let p = d.dir.join(format!("{i}.jpg"));
        pn_media::save_image(&p, &Image { w: *w, h: *h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Jpeg, 0.95).unwrap();
        d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone()
    }).collect();
    let c = d.f.call("photo", json!({"op": "album", "name": "R", "ids": ids}))["added"][0]["clip"].clone();
    for k in 0..12 {
        let (x, y) = (0.06 + 0.16 * (k / 2) as f32, if k % 2 == 0 { 0.005 } else { 0.995 });
        d.f.call("photo", json!({"op": "repair", "ids": [c], "points": [[x, y], [x + 0.05, y]], "radius": 0.02}));
    }
    let o = d.f.call("photo", json!({"op": "export", "ids": [c], "folder": d.dir.join("rim"), "format": "png", "space": "srgb", "metadata": "none"}));
    let i = pn_media::load_image(Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap();
    let dark = i.px.iter().enumerate().filter(|(_, p)| p[1] < 0.6).map(|(k, _)| (k as u32 % i.w, k as u32 / i.w)).collect::<Vec<_>>();
    assert!(dark.is_empty(), "{} black pixels, from {:?} on", dark.len(), dark[0]);
}
/// A picture with tones, fine detail and coarse shapes, of whole codes (as it was made for 0.4.1); its first pixel says which one it is.
fn pattern(w: u32, h: u32, n: u32) -> Image {
    let px = (0..h)
        .flat_map(|y| (0..w).map(move |x| (x, y)))
        .map(|(x, y)| {
            let (x, y, w, h) = (x as i64, y as i64, w as i64, h as i64);
            let mut b = 50 + x * 140 / (w - 1) + y * 30 / (h - 1);
            b += if (x / 48 + y / 48) % 2 == 0 { 28 } else { 0 };
            b += if (x / 3 + y / 3) % 2 == 0 && y < h / 2 { 10 } else { 0 };
            b -= if (x - w / 3).pow(2) + (y - h / 2).pow(2) < (h / 6).pow(2) { 35 } else { 0 };
            let b = if x == 0 && y == 0 { n as i64 } else { b.clamp(0, 255) };
            let v = if x == 0 && y == 0 { [b; 3] } else { [b, b * 9 / 10, b * 8 / 10] };
            let [r, g, bl] = v.map(|c| c as f32 / 255.0);
            [r, g, bl, 1.0]
        })
        .collect();
    Image { w, h, px, color_space: "srgb".into() }
}
/// An album that 0.4.1 saved, of photos of both orientations in a square frame: clarity, texture, less haze and sharpening look as they looked there (how large these
/// are went by the frame then; by the photo, a landscape one is two thirds as large here, and differs by 0.6 to 1.5 codes in the mean, by 6.4 at most).
#[test]
fn effects_of_an_album_of_0_4_are_as_they_were() {
    let d = desk("shape-041");
    for (n, (w, h)) in [(600, 400), (600, 400), (600, 400), (600, 400), (600, 400), (400, 600)].into_iter().enumerate() {
        let name = if n < 5 { format!("l{}.png", n + 1) } else { "p1.png".into() };
        std::fs::write(d.dir.join(name), pn_media::encode_image(&pattern(w, h, n as u32 + 1), pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
    }
    let f = d.dir.join("album.pounce");
    std::fs::write(&f, include_str!("photo_shape_041.json").replace("\"@/", &format!("\"{}/", d.dir.display()))).unwrap();
    d.f.call("project", json!({"op": "open", "path": f}));
    let o = d.f.call("photo", json!({"op": "export", "album": "A", "folder": d.dir.join("out"), "format": "png", "space": "srgb", "metadata": "none"}));
    let made = |name: &str| -> Image {
        let p = o["photos"].as_array().unwrap().iter().find(|p| p["path"].as_str().unwrap().ends_with(name)).unwrap();
        pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap()
    };
    // red of 8 bits as 0.4.1 exported it, where it is most otherwise by the photo
    let was = [
        ("l1.png", "clarity", [(226, 154, 82.0), (274, 181, 161.5), (241, 241, 116.1)]),
        ("l2.png", "texture", [(133, 193, 140.7), (193, 133, 150.9), (574, 94, 236.1)]),
        ("l3.png", "dehaze", [(124, 383, 95.8), (24, 383, 74.0), (218, 383, 117.5)]),
        ("l5.png", "sharpening", [(147, 240, 131.6), (253, 239, 89.4), (258, 168, 161.6)]),
    ];
    let mut bad = vec![];
    for (name, what, at) in was {
        let i = made(name);
        for (x, y, code) in at {
            let now = i.px[y * i.w as usize + x][0] * 255.0;
            if (now - code).abs() > 0.5 {
                bad.push(format!("{what} at {x} {y}: {now:.1} and not {code}"))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
    // and it says so
    let got = d.f.call("photo", json!({"op": "get", "ids": ["clip:9"]}));
    assert!(got["photos"][0]["as_in_0_4"].to_string().contains("by the frame of the album"), "{got}");
}
