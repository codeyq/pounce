//! Photos that are written into a folder while one photographs: each comes into an album, developed as the one before it.
mod cutting;
mod photos;
use photos::*;
use serde_json::{Value, json};
use std::path::Path;
use std::time::{Duration, Instant};

/// Looks into the folders as often as a person waits so many seconds.
struct Clock<'a>(&'a Desk, Instant, f64);
impl Clock<'_> {
    fn wait(&mut self, s: f64) -> usize {
        let n = (s / 0.5).ceil() as usize;
        (0..n).map(|_| {
            self.2 += 0.5;
            pn_gpu::autorelease(|| pn_engine::watched::poll(&self.0.f.app.engine, self.1 + Duration::from_secs_f64(self.2), pn_engine::watched::REST)).len()
        }).sum()
    }
}
fn list(d: &Desk, album: &str) -> Vec<Value> {
    d.f.call("photo", json!({"op": "list", "album": album}))["photos"].as_array().unwrap().clone()
}
#[test]
fn photos_come_as_they_are_taken() {
    let (d, src) = (desk("follow"), desk("follow source"));
    let dir = d.dir.join("Studio");
    std::fs::create_dir_all(&dir).unwrap();
    for (i, t) in [USUAL, Taken { at: 2, moved: 0.02, ..USUAL }, Taken { at: 300, scene: 2, ..USUAL }].into_iter().enumerate() {
        src.photo(&format!("DSC_000{i}.jpg"), t);
    }
    let shoot = |n: usize| std::fs::copy(src.dir.join(format!("DSC_000{n}.jpg")), dir.join(format!("DSC_000{n}.jpg"))).unwrap();
    // (what lies there already is left)
    std::fs::copy(src.dir.join("DSC_0002.jpg"), dir.join("OLD_0001.jpg")).unwrap();
    let o = d.f.call("photo", json!({"op": "follow", "folder": dir}));
    assert_eq!((o["follows"][0]["folder"].as_str(), &o["follows"][0]["album"]), (dir.to_str(), &Value::Null), "{o}");
    let mut t = Clock(&d, Instant::now(), 0.0);
    assert_eq!(t.wait(3.0), 0);
    shoot(0);
    // (who photographs waits for it)
    assert_eq!(t.wait(2.0), 1, "{}", d.f.call("photo", json!({"op": "follow"})));
    let l = list(&d, "Studio");
    assert_eq!(l.len(), 1);
    d.f.call("photo", json!({"op": "edit", "ids": [l[0]["clip"]], "values": {"exposure": -0.5, "saturation": -100}}));
    // one that is like it is of its group: one edit for both, now and later
    shoot(1);
    assert_eq!(t.wait(2.0), 1);
    let l = list(&d, "Studio");
    let set = |l: &Value| -> u64 {
        let id: u64 = l["clip"].as_str().unwrap().strip_prefix("clip:").unwrap().parse().unwrap();
        d.f.app.project().sequences.values().find_map(|s| s.clip(id)).unwrap().group
    };
    assert_eq!((l.len(), set(&l[0]) != 0, set(&l[0])), (2, true, set(&l[1])), "{l:?}");
    // one of something else gets the settings, and has an edit of its own
    shoot(2);
    assert_eq!(t.wait(2.0), 1);
    let l = list(&d, "Studio");
    assert_eq!(l.len(), 3);
    assert!(set(&l[2]) == 0, "{l:?}");
    let o = d.f.call("photo", json!({"op": "export", "album": "Studio", "folder": d.dir.join("now"), "format": "png", "space": "srgb", "metadata": "none"}));
    let grey = |p: &Value| pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap().px.iter().all(|p| (p[0] - p[2]).abs() < 0.02);
    assert!(o["photos"].as_array().unwrap().iter().all(grey), "all of them look as the first one");
    let e = d.f.no("photo", json!({"op": "follow", "folder": d.dir.join("nowhere")}));
    assert!(e.contains("is no folder"), "{e}");
    let o = d.f.call("photo", json!({"op": "follow", "folder": dir, "stop": true}));
    assert_eq!(o["follows"], json!([]), "{o}");
    assert!(d.f.no("photo", json!({"op": "follow", "folder": dir, "stop": true})).contains("is not followed"));
}
/// A camera sends the small picture first: its camera RAW takes its place, with the stars that it was given meanwhile. A RAW that came first is the photo already.
#[test]
fn camera_raw_takes_the_place_of_its_picture() {
    let (d, src) = (desk("follow-raw"), desk("follow-raw source"));
    let dir = d.dir.join("Studio");
    std::fs::create_dir_all(&dir).unwrap();
    d.f.call("photo", json!({"op": "follow", "folder": dir, "new_album": "Portraits"}));
    let mut t = Clock(&d, Instant::now(), 0.0);
    let raw = |name: &str, at: u32| {
        let px = (0..600 * 400).map(|i| [0.1, 0.12, 0.2 + 0.2 * ((i / 40) % 2) as f32].map(half::f16::from_f32)).collect();
        let says = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("date", &format!("2026:05:04 10:{:02}:{:02}", at / 60, at % 60))];
        let says = says.map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
        let d = pn_media::dng(&pn_media::Light { w: 600, h: 400, px, full: 1.0, kelvin: 4300.0, tint: 6.0 }, &pn_media::Dng { says, ..Default::default() }).unwrap();
        std::fs::write(dir.join(name), d).unwrap()
    };
    src.photo("A.jpg", USUAL);
    src.photo("B.jpg", Taken { at: 40, scene: 2, ..USUAL });
    std::fs::copy(src.dir.join("A.jpg"), dir.join("A.jpg")).unwrap();
    assert_eq!(t.wait(2.0), 1);
    d.f.call("photo", json!({"op": "tag", "ids": [list(&d, "Portraits")[0]["clip"]], "rating": 4}));
    raw("A.dng", 0);
    assert_eq!(t.wait(2.0), 1);
    let l = list(&d, "Portraits");
    assert_eq!((l.len(), l[0]["name"].as_str(), &l[0]["rating"]), (1, Some("A.dng"), &json!(4)), "{l:?}");
    raw("B.dng", 40);
    std::fs::copy(src.dir.join("B.jpg"), dir.join("B.jpg")).unwrap();
    t.wait(2.0);
    let names: Vec<String> = list(&d, "Portraits").iter().map(|p| p["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["A.dng", "B.dng"]);
}
/// The RAW of a picture that was cropped and given a mask cannot be developed (the photo before it, which it is compared with, has gone from the disk): what was
/// done to the picture is on the RAW all the same, the picture is gone, and one undo takes back all of what came.
#[test]
fn what_was_done_to_the_picture_stays_when_its_raw_cannot_be_developed() {
    let (d, src) = (desk("follow-undeveloped"), desk("follow-undeveloped source"));
    let dir = d.dir.join("Studio");
    std::fs::create_dir_all(&dir).unwrap();
    d.f.call("photo", json!({"op": "follow", "folder": dir, "new_album": "Shoot"}));
    let mut t = Clock(&d, Instant::now(), 0.0);
    src.photo("A.jpg", USUAL);
    src.photo("B.jpg", Taken { at: 40, scene: 2, ..USUAL });
    std::fs::copy(src.dir.join("A.jpg"), dir.join("A.jpg")).unwrap();
    assert_eq!(t.wait(2.0), 1);
    std::fs::remove_file(dir.join("A.jpg")).unwrap();
    std::fs::copy(src.dir.join("B.jpg"), dir.join("B.jpg")).unwrap();
    assert_eq!(t.wait(2.0), 1);
    let b = list(&d, "Shoot")[1]["clip"].clone();
    d.f.call("photo", json!({"op": "edit", "ids": [b], "values": {"crop": [0.1, 0.1, 0.6, 0.6]}}));
    d.f.call("photo", json!({"op": "mask", "ids": [b], "part": "radial", "points": [[0.5, 0.5], [0.6, 0.6]], "values": {"exposure": -2}}));
    let before = d.f.app.engine.doc.history().len();
    let px = (0..600 * 400).map(|i| [0.1, 0.12, 0.2 + 0.2 * ((i / 40) % 2) as f32].map(half::f16::from_f32)).collect();
    let says = [("camera.make", "NIKON CORPORATION"), ("camera.model", "NIKON Z f"), ("date", "2026:05:04 10:00:40")];
    let says = says.map(|(k, v)| (k.to_string(), v.to_string())).into_iter().collect();
    std::fs::write(dir.join("B.dng"), pn_media::dng(&pn_media::Light { w: 600, h: 400, px, full: 1.0, kelvin: 4300.0, tint: 6.0 }, &pn_media::Dng { says, ..Default::default() }).unwrap()).unwrap();
    assert_eq!(t.wait(2.0), 1);
    let l = list(&d, "Shoot");
    let names: Vec<&str> = l.iter().map(|p| p["name"].as_str().unwrap()).collect();
    let g = d.f.call("photo", json!({"op": "get", "ids": [l[1]["clip"]]}));
    let crop: Vec<f64> = g["photos"][0]["crop"].as_array().unwrap().iter().map(|x| (x.as_f64().unwrap() * 100.0).round() / 100.0).collect();
    let id: u64 = l[1]["clip"].as_str().unwrap().strip_prefix("clip:").unwrap().parse().unwrap();
    let p = d.f.app.project();
    let c = p.sequences.values().find_map(|s| s.clip(id)).unwrap();
    let windows = c.grade.iter().flat_map(|g| &g.nodes).map(|n| n.windows.len()).sum::<usize>();
    let steps = d.f.app.engine.doc.history().len() - before;
    assert_eq!((names, crop, windows > 0, steps), (vec!["A.jpg", "B.dng"], vec![0.1, 0.1, 0.6, 0.6], true, 1), "{g}");
    d.f.undo();
    let names: Vec<String> = list(&d, "Shoot").iter().map(|p| p["name"].as_str().unwrap().to_string()).collect();
    assert_eq!(names, ["A.jpg", "B.jpg"]);
}
