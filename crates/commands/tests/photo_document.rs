//! Photos for documents: somebody before an even ground, with a head of the size that is asked for.
mod cutting;
mod photos;
use photos::*;
use serde_json::json;
use std::path::{Path, PathBuf};

fn people(d: &Desk, names: &[&str]) {
    let from = Path::new(env!("CARGO_MANIFEST_DIR")).join("../vision/tests/people");
    let o = d.f.call("media_import", json!({"paths": names.iter().map(|n| from.join(n)).collect::<Vec<PathBuf>>()}));
    let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
    d.f.call("photo", json!({"op": "album", "name": "P", "ids": ids}));
}
fn is(p: [f32; 4], c: [u8; 3]) -> bool {
    (0..3).all(|k| (p[k] * 255.0 - c[k] as f32).abs() < 9.0)
}
#[test]
fn somebody_stands_before_an_even_ground() {
    let d = desk("document");
    people(&d, &["jaw.jpg", "pale.jpg"]);
    let to = d.dir.join("out");
    std::fs::create_dir_all(&to).unwrap();
    for (kind, ground, colour, size) in [("one_inch", "blue", [67, 142, 219], [295u32, 413u32]), ("us_visa", "white", [255, 255, 255], [600, 600])] {
        let o = d.f.call("photo", json!({"op": "document", "album": "P", "folder": to, "document": kind, "background": ground, "sheet": true}));
        assert_eq!((o["photos"].as_array().unwrap().len(), &o["photos"][0]["size"]), (2, &json!(size)), "{o}");
        for x in o["photos"].as_array().unwrap() {
            let f: Vec<&Path> = x["files"].as_array().unwrap().iter().map(|f| Path::new(f.as_str().unwrap())).collect();
            let i = pn_media::load_image(f[0]).unwrap();
            assert_eq!([i.w, i.h], size);
            let at = |x: u32, y: u32| i.px[(y * i.w + x) as usize];
            // the ground in the corners above; somebody in the middle, and below
            assert!([(4, 4), (i.w - 5, 4), (4, i.h / 4), (i.w - 5, i.h / 8)].iter().all(|q| is(at(q.0, q.1), colour)), "{kind} {:?}", f[0]);
            assert!(!is(at(i.w / 2, i.h / 2), colour) && !is(at(i.w / 2, i.h - 5), colour));
            // the hair begins where it has to
            let hair = (0..i.h).find(|y| (0..i.w).filter(|x| !is(at(*x, *y), colour)).count() as u32 > i.w / 12).unwrap() as f64 / i.h as f64;
            assert!((0.05..0.17).contains(&hair), "{kind} {:?}: {hair}", f[0]);
            let s = pn_media::load_image(f[1]).unwrap();
            assert!(matches!((s.w, s.h), (1800, 1200) | (1200, 1800)));
        }
    }
    // what is there stays; a photo without anybody
    let e = d.f.no("photo", json!({"op": "document", "album": "P", "folder": to, "background": "blue"}));
    assert!(e.contains("_one_inch.jpg"), "{e}");
    let d = desk("document-nobody");
    d.album(&[USUAL]);
    let e = d.f.no("photo", json!({"op": "document", "album": "A", "folder": d.dir}));
    assert!(e.contains("no face"), "{e}");
}
/// Cut out: a PNG that is transparent around somebody, and as it was where they are.
#[test]
fn somebody_is_cut_out() {
    let d = desk("cutout");
    people(&d, &["jaw.jpg", "suit.jpg"]);
    let to = d.dir.join("out");
    std::fs::create_dir_all(&to).unwrap();
    let o = d.f.call("photo", json!({"op": "cutout", "album": "P", "folder": to}));
    for x in o["photos"].as_array().unwrap() {
        assert_eq!(x["of"], "people", "{o}");
        let i = pn_media::load_image(Path::new(x["path"].as_str().unwrap())).unwrap();
        assert_eq!(x["size"], json!([i.w, i.h]));
        let share = |f: &dyn Fn(f32) -> bool| i.px.iter().filter(|p| f(p[3])).count() as f64 / i.px.len() as f64;
        assert!(share(&|a| a < 0.02) > 0.08 && share(&|a| a > 0.98) > 0.3, "{} {}", share(&|a| a < 0.02), share(&|a| a > 0.98));
        // above them, at both sides, is nothing; they are in the middle
        let at = |u: f32, v: f32| i.px[((v * i.h as f32) as u32 * i.w + (u * i.w as f32) as u32) as usize][3];
        assert!(at(0.01, 0.01) < 0.02 && at(0.99, 0.01) < 0.02 && at(0.5, 0.6) > 0.98);
    }
    let e = d.f.no("photo", json!({"op": "cutout", "album": "P", "folder": to}));
    assert!(e.contains("_cutout.png"), "{e}");
}
