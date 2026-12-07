//! Auto on a photo develops what it compares with the camera's picture once, and the whole photo that its lens is looked at in once.
//! (A program of its own: the counts are of the whole process.)
mod cutting;
mod photos;
use half::f16;
use photos::*;
use pn_media::{Image, Light};
use serde_json::json;

#[test]
fn a_photo_is_developed_once_for_each_size() {
    let d = desk("first");
    let (w, h) = (1200usize, 800usize);
    let raw = |name: &str, k: f32| {
        // blocks of grey and colour, with light from dark to bright across
        let see = |i: usize| -> [f32; 3] {
            let (x, y) = (i % w, i / w);
            let v = 0.02 + 0.6 * (((x / 40 + y / 40) % 7) as f32 / 7.0) * k * (0.4 + x as f32 / w as f32);
            [v * 1.1, v, v * (0.8 + 0.4 * ((y / 80) % 2) as f32)]
        };
        let px = (0..w * h).map(|i| { let c = see(i).map(|v| pn_color::Transfer::Srgb.encode((v as f64 * 2.0).min(1.0)) as f32); [c[0], c[1], c[2], 1.0] }).collect();
        let says = [("camera.make", "TEST"), ("camera.model", "TEST CAMERA"), ("lens", "TEST 24-70"), ("focal_length", "50")].map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
        let dng = pn_media::Dng { says, preview: Some(Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() }), ..Default::default() };
        let f = d.dir.join(name);
        std::fs::write(&f, pn_media::dng(&Light { w, h, px: (0..w * h).map(|i| see(i).map(f16::from_f32)).collect(), full: 1.0, kelvin: 5500.0, tint: 0.0 }, &dng).unwrap()).unwrap();
        f
    };
    let files = [raw("A.dng", 1.0), raw("B.dng", 0.8)];
    let ids: Vec<_> = d.f.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "F", "ids": ids, "plain": true}));
    let clips: Vec<_> = o["added"].as_array().unwrap().iter().map(|a| a["clip"].clone()).collect();
    let developed = || pn_base::perf::stat("media.develop_raw").snapshot().count;
    let before = developed();
    d.f.call("photo", json!({"op": "auto", "ids": [clips[0]]}));
    let first = developed() - before;
    let before = developed();
    d.f.call("photo", json!({"op": "auto", "ids": [clips[1]]}));
    let next = developed() - before;
    eprintln!("develops: first {first}, next {next}");
    assert_eq!(first, 2, "the first photo of a lens: small to be compared, whole for its lens");
    assert_eq!(next, 1, "the next of the same lens: small to be compared");
}
