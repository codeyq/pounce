//! What a lens leaves at edges is looked for once for a camera, a lens and a focal length: Auto on one photo after another of it does not develop each whole.
//! (A program of its own: the count is of the whole process.)
mod cutting;
mod photos;
use half::f16;
use photos::*;
use pn_media::{Image, Light};
use serde_json::json;

#[test]
fn a_lens_is_looked_at_once() {
    let d = desk("lens");
    let (w, h) = (1200usize, 800usize);
    let raw = |name: &str, focal: &str, k: f32| {
        // blocks of grey and colour, with light from dark to bright across
        let see = |i: usize| -> [f32; 3] {
            let (x, y) = (i % w, i / w);
            let v = 0.02 + 0.6 * (((x / 40 + y / 40) % 7) as f32 / 7.0) * k * (0.4 + x as f32 / w as f32);
            [v * 1.1, v, v * (0.8 + 0.4 * ((y / 80) % 2) as f32)]
        };
        let px = (0..w * h).map(|i| { let c = see(i).map(|v| pn_color::Transfer::Srgb.encode((v as f64 * 2.0).min(1.0)) as f32); [c[0], c[1], c[2], 1.0] }).collect();
        let says = [("camera.make", "TEST"), ("camera.model", "TEST CAMERA"), ("lens", "TEST 24-70"), ("focal_length", focal)].map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
        let dng = pn_media::Dng { says, preview: Some(Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() }), ..Default::default() };
        let f = d.dir.join(name);
        std::fs::write(&f, pn_media::dng(&Light { w, h, px: (0..w * h).map(|i| see(i).map(f16::from_f32)).collect(), full: 1.0, kelvin: 5500.0, tint: 0.0 }, &dng).unwrap()).unwrap();
        f
    };
    let files = [raw("A.dng", "50", 1.0), raw("B.dng", "50", 0.8), raw("C.dng", "35", 0.9)];
    let ids: Vec<_> = d.f.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "L", "ids": ids, "plain": true}));
    let clips: Vec<_> = o["added"].as_array().unwrap().iter().map(|a| a["clip"].clone()).collect();
    let looked = pn_commands::tools::photo_effects::lenses_looked_at;
    let before = looked();
    d.f.call("photo", json!({"op": "auto", "ids": [clips[0]]}));
    assert_eq!(looked(), before + 1, "the lens of the first photo is looked at");
    d.f.call("photo", json!({"op": "auto", "ids": [clips[1]]}));
    assert_eq!(looked(), before + 1, "the same lens at the same focal length is looked at again");
    d.f.call("photo", json!({"op": "auto", "ids": [clips[2]]}));
    assert_eq!(looked(), before + 2, "another focal length is not looked at");
}
