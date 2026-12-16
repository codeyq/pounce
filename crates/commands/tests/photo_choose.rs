//! Photographs chosen among many: which one of a set is the sharpest, sets that photos join and leave by hand, smart albums over all albums, and a card that is copied
//! with the stars it was given. And where they go: what is lost there, and paper.
mod cutting;
mod photos;
use photos::*;
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};

fn apart(a: &Image, b: &Image) -> f32 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
fn clip(d: &Desk, id: &str) -> pn_model::ClipRef {
    let id = id.strip_prefix("clip:").unwrap().parse().unwrap();
    d.f.app.project().sequences.values().find_map(|s| s.clip(id).cloned()).unwrap()
}
/// A wall of bricks, blurred by so many pixels.
fn wall(d: &Desk, name: &str, blur: f32, light: f32) -> String {
    let (w, h) = (1200u32, 800u32);
    let edge = |x: f32| (x / blur.max(0.6) + 0.5).clamp(0.0, 1.0);
    let px = (0..w * h).map(|i| {
        let (x, y) = ((i % w) as f32, (i / w) as f32);
        let (u, v) = ((x + 23.0 * ((y / 31.0) as i32 % 2) as f32).rem_euclid(61.0), y.rem_euclid(31.0));
        let g = light * (0.25 + 0.45 * edge(u - 5.0) * edge(57.0 - u) * edge(v - 4.0) * edge(28.0 - v));
        [g, g * 0.8, g * 0.6, 1.0]
    }).collect();
    let p = d.dir.join(name);
    pn_media::save_image(&p, &Image { w, h, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 0.95).unwrap();
    d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
#[test]
fn the_sharpest_of_a_set_is_named() {
    let d = desk("sharp");
    let ids = [wall(&d, "a.jpg", 3.0, 1.0), wall(&d, "b.jpg", 1.0, 0.7), wall(&d, "c.jpg", 4.0, 1.1), wall(&d, "d.jpg", 3.2, 1.0)];
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let c: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    assert!(d.f.no("photo", json!({"op": "sharpest", "ids": [c[0]]})).contains("compared with others"));
    let before = d.f.app.engine.doc.revision();
    let o = d.f.call("photo", json!({"op": "sharpest", "ids": c}));
    assert_eq!(o["sets"][0]["sharpest"], json!(c[1]), "{o}");
    assert!(o["sets"][0]["sharper_percent"].as_f64().unwrap() > 10.0 && o["sets"][0]["seen_at"] == "photo", "{o}");
    assert_eq!(d.f.app.engine.doc.revision(), before, "it is only said");
    // one of a set stands for it; none is named where they are alike
    d.f.call("grade_group", json!({"op": "add", "clips": [c[0], c[3]], "timeline": "A"}));
    let o = d.f.call("photo", json!({"op": "sharpest", "ids": [c[3]]}));
    assert!(o["sets"][0].get("sharpest").is_none() && o["sets"][0]["photos"].as_array().unwrap().len() == 2, "{o}");
}
#[test]
fn photos_join_a_set_and_leave_it() {
    let d = desk("join");
    let c = d.album(&[USUAL, Taken { at: 1, moved: 0.02, ..USUAL }, Taken { at: 300, scene: 2, ..USUAL }, Taken { at: 500, shutter: 125, ..USUAL }]);
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    assert!(clip(&d, &c[0]).group != 0 && clip(&d, &c[3]).group == 0);
    d.f.call("photo", json!({"op": "edit", "ids": [c[0]], "values": {"exposure": -0.5, "grain": 20}}));
    d.f.call("photo", json!({"op": "edit", "ids": [c[3]], "values": {"exposure": 1.0, "crop": [0.0, 0.0, 0.5, 1.0]}}));
    let was = d.out("was");
    let o = d.f.call("photo", json!({"op": "join", "ids": [c[3]], "to": c[1]}));
    assert_eq!((o["photos"].as_u64(), clip(&d, &c[3]).group), (Some(3), clip(&d, &c[0]).group));
    // it looks as the others do: what its camera let in more is evened, what it had of its own is gone, its crop is not
    let now = d.out("joined");
    assert!((now[3].1 / now[0].1).log2().abs() < 0.25, "{} {}", now[3].1, now[0].1);
    assert_eq!((now[3].0.w, apart(&now[0].0, &was[0].0)), (300, 0.0));
    // what it got of its own goes again when it is put there once more
    d.f.call("photo", json!({"op": "edit", "ids": [c[3]], "alone": true, "values": {"exposure": 2.0}}));
    assert!(pn_commands::tools::photo_copy::differs(&d.f.app.project(), &clip(&d, &c[3])) && !pn_commands::tools::photo_copy::differs(&d.f.app.project(), &clip(&d, &c[0])));
    d.f.call("photo", json!({"op": "join", "ids": [c[3]], "to": c[0]}));
    let again = apart(&d.out("again")[3].0, &now[3].0);
    assert!(again < 0.02 && !pn_commands::tools::photo_copy::differs(&d.f.app.project(), &clip(&d, &c[3])), "{again}");
    // in another album that has some of them, too: a photo is there once, whichever albums it is in
    let m: Vec<String> = [0, 1, 2].iter().map(|i| format!("media:{}", clip(&d, &c[*i]).media)).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "Best", "ids": m}));
    let b: Vec<String> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect();
    let o = d.f.call("photo", json!({"op": "join", "ids": [b[2]], "to": b[0]}));
    assert_eq!((o["photos"].as_u64(), clip(&d, &c[2]).group), (Some(4), clip(&d, &c[0]).group), "{o}");
    d.f.undo();
    d.f.call("timeline", json!({"op": "delete", "timeline": "Best"}));
    // out of it as it looks, and back: nothing is there twice
    d.f.call("photo", json!({"op": "leave", "ids": [c[3]], "as_seen": true}));
    assert_eq!(clip(&d, &c[3]).group, 0);
    let out = d.out("out");
    assert!(apart(&out[3].0, &now[3].0) < 0.02, "{}", apart(&out[3].0, &now[3].0));
    d.f.call("photo", json!({"op": "join", "ids": [c[3]], "to": format!("group:{}", clip(&d, &c[0]).group)}));
    let back = d.out("back");
    assert!(apart(&back[3].0, &now[3].0) < 0.02, "{}", apart(&back[3].0, &now[3].0));
    // without its look
    d.f.call("photo", json!({"op": "leave", "ids": [c[1]]}));
    assert!(apart(&d.out("plain")[1].0, &was[1].0) > 0.05);
    // two that are in none become one: what was done to the one is done to both
    d.f.call("photo", json!({"op": "edit", "ids": [c[1]], "values": {"saturation": -100}}));
    d.f.call("photo", json!({"op": "join", "ids": [c[2]], "to": c[1]}));
    let grey = |i: &Image| i.px.iter().all(|p| (p[0] - p[2]).abs() < 0.02);
    let o = d.out("pair");
    assert!(grey(&o[1].0) && grey(&o[2].0) && !grey(&o[0].0));
}
/// Every operation takes a photo by its file (media:7) or by its place in an album (clip:12).
#[test]
fn an_album_takes_photos_by_their_clips() {
    let d = desk("clips");
    let c = d.album(&[USUAL, Taken { at: 300, scene: 2, ..USUAL }]);
    let o = d.f.call("photo", json!({"op": "album", "name": "B", "ids": [c[1], c[0]]}));
    let m = |id: &str| clip(&d, id).media;
    let b: Vec<u64> = o["added"].as_array().unwrap().iter().map(|x| m(x["clip"].as_str().unwrap())).collect();
    assert_eq!(b, [m(&c[1]), m(&c[0])], "{o}");
    assert!(d.f.no("photo", json!({"op": "album", "name": "C", "ids": ["clip:999"]})).contains("not in this project"));
}
#[test]
fn a_smart_album_finds_photos_of_all_albums() {
    let d = desk("smart");
    let a: Vec<String> = (0..3).map(|i| d.photo(&format!("DSC_000{i}.jpg"), Taken { at: i * 100, scene: i, ..USUAL })).collect();
    d.f.call("photo", json!({"op": "album", "name": "A", "ids": a[..2]}));
    d.f.call("photo", json!({"op": "album", "name": "B", "ids": a[1..]}));
    d.f.call("photo", json!({"op": "tag", "ids": a[1..], "rating": 5}));
    let b = d.f.call("media_set", json!({"op": "bin_create", "name": "Best", "query": "kind:still rating:>=4"}));
    let o = d.f.call("photo", json!({"op": "list", "album": "Best"}));
    let names = |o: &Value| o["photos"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()[7..8].to_string()).collect::<String>();
    assert_eq!(names(&o), "12", "one of each album, and the one that is in both once: {o}");
    assert!(o["photos"].as_array().unwrap().iter().all(|p| p["clip"].is_string()));
    let all = o["albums"].as_array().unwrap();
    let best = all.iter().find(|x| x["name"] == "Best").unwrap();
    assert_eq!((&best["photos"], &best["looks_for"]), (&json!(2), &json!("rating:>=4")));
    assert_eq!(names(&d.f.call("photo", json!({"op": "list", "album": best["album"], "text": "scene"}))), "");
    assert!(b["bin"].is_string() || b["bin"].is_number(), "{b}");
}
#[test]
fn a_card_is_copied_with_its_stars() {
    let d = desk("card");
    d.photo("DSC_0000.jpg", USUAL);
    let card = d.dir.join("card/DCIM/100NIKON");
    std::fs::create_dir_all(&card).unwrap();
    // two that are new, and one that is here already under another name
    let src = desk("card source");
    for (i, n) in [(1, "DSC_0101.jpg"), (2, "DSC_0102.jpg")] {
        src.photo(n, Taken { scene: i, ..USUAL });
        std::fs::copy(src.dir.join(n), card.join(n)).unwrap();
    }
    std::fs::copy(d.dir.join("DSC_0000.jpg"), card.join("DSC_0100.jpg")).unwrap();
    let o = d.f.call("photo", json!({"op": "incoming", "folder": d.dir.join("card")}));
    let mut new: Vec<String> = o["new"].as_array().unwrap().iter().map(|p| p.as_str().unwrap().to_string()).collect();
    new.sort();
    assert_eq!((new.len(), &o["here_count"]), (2, &json!(1)));
    let p0 = serde_json::to_string(&*d.f.app.project()).unwrap();
    let no = d.f.no("photo", json!({"op": "ingest", "paths": new, "to": d.dir.join("copies"), "ratings": {"/elsewhere.jpg": 3}}));
    assert!(no.contains("none of the paths"), "{no}");
    let o = d.f.call("photo", json!({"op": "ingest", "paths": new, "to": d.dir.join("copies"), "name": "Day", "new_album": "Dunes", "ratings": {&new[1]: 4}}));
    assert_eq!((o["copied"].as_u64(), &o["album_name"]), (Some(2), &json!("Dunes")), "{o}");
    let l = d.f.call("photo", json!({"op": "list", "album": "Dunes"}));
    let stars: Vec<i64> = l["photos"].as_array().unwrap().iter().map(|p| p["rating"].as_i64().unwrap()).collect();
    assert_eq!(stars, [0, 4]);
    assert!(d.dir.join("copies/Day/DSC_0101.jpg").exists());
    d.f.app.engine.doc.undo();
    assert_eq!(serde_json::to_string(&*d.f.app.project()).unwrap(), p0, "one step");
}
/// A printer's profile that every Mac has.
const PAPER: &str = "/System/Library/ColorSync/Profiles/Generic CMYK Profile.icc";
/// The left half is grey, the right half a green that only a wide screen has.
fn half_green(d: &Desk, name: &str) -> String {
    let (w, h) = (300u32, 200u32);
    let px = (0..w * h).map(|i| if i % w < w / 2 { [0.5, 0.5, 0.5, 1.0] } else { [0.1, 1.0, 0.1, 1.0] }).collect();
    let p = d.dir.join(name);
    pn_media::save_image(&p, &Image { w, h, px, color_space: "display-p3".into() }, ImageFormat::Png16, 1.0).unwrap();
    d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].as_str().unwrap().to_string()
}
#[test]
fn what_a_photo_loses_elsewhere_is_said() {
    let d = desk("proof");
    let ids = [half_green(&d, "a.png"), d.photo("DSC_0001.jpg", USUAL)];
    d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids}));
    let lost = |a: Value| -> Vec<f64> {
        let mut v = json!({"op": "proof", "album": "A"});
        a.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        d.f.call("photo", v)["photos"].as_array().unwrap().iter().map(|p| p["lost_percent"].as_f64().unwrap()).collect()
    };
    let (srgb, p3, paper) = (lost(json!({})), lost(json!({"space": "display-p3"})), lost(json!({"profile": PAPER})));
    assert!((srgb[0] - 50.0).abs() < 2.0 && srgb[1] < 1.0, "{srgb:?}");
    assert!(p3[0] < 2.0 && (paper[0] - 50.0).abs() < 2.0, "{p3:?} {paper:?}");
    let no = d.f.no("photo", json!({"op": "proof", "album": "A", "profile": "no such paper"}));
    assert!(no.contains("there is no 'no such paper'"), "{no}");
    assert!(d.f.call("photo", json!({"op": "proof"}))["printers"].is_array());
    // the table that the viewer shows paper by: grey stays, the green becomes another one, or is marked
    let (plain, mark) = ([0.5f32, 0.5, 0.5], [0.0f32, 1.0, 0.0]);
    let read = |m: bool| -> Vec<[f32; 3]> {
        let f = pn_commands::tools::photo_proof::lut(std::path::Path::new(PAPER), "display-p3", m).unwrap();
        std::fs::read_to_string(f).unwrap().lines().skip(1).map(|l| { let v: Vec<f32> = l.split(' ').map(|x| x.parse().unwrap()).collect(); [v[0], v[1], v[2]] }).collect()
    };
    let at = |v: &[[f32; 3]], c: [f32; 3]| { let i = c.map(|x| (x * 32.0).round() as usize); v[i[0] + 33 * (i[1] + 33 * i[2])] };
    let far = |a: [f32; 3], b: [f32; 3]| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max);
    let (a, b) = (read(false), read(true));
    assert!(a.len() == 33 * 33 * 33 && far(at(&a, plain), plain) < 0.04 && far(at(&a, mark), mark) > 0.2, "{:?} {:?}", at(&a, plain), at(&a, mark));
    assert!(far(at(&b, mark), [0.44; 3]) < 0.01 && far(at(&b, plain), plain) < 0.04);
}
#[test]
fn photos_go_onto_paper() {
    let d = desk("print");
    let c = d.album(&[USUAL, Taken { at: 100, scene: 1, ..USUAL }, Taken { at: 200, scene: 2, ..USUAL }, Taken { at: 300, scene: 3, ..USUAL }]);
    d.f.call("edit", json!({"op": "disable", "clips": [c[3]], "timeline": "A"}));
    let to = d.dir.join("out.pdf");
    let o = d.f.call("photo", json!({"op": "print", "album": "A", "path": to}));
    assert_eq!((&o["photos"], &o["pages"], &o["paper_mm"]), (&json!(3), &json!(3), &json!([297.0, 210.0])), "rejected ones are not printed, and the page lies as they do");
    let b = std::fs::read(&to).unwrap();
    let has = |b: &[u8], t: &str| b.windows(t.len()).any(|w| w == t.as_bytes());
    assert!(b.starts_with(b"%PDF") && has(&b, "/ICCBased") && !has(&b, "/DeviceCMYK"));
    assert!(pn_interchange::report::pdf::text_of(&b).is_empty(), "nothing but the photos");
    // as many pixels as the place has room for: these have fewer
    assert!(has(&b, "/Width 600"), "no pixel is made up");
    assert!(d.f.no("photo", json!({"op": "print", "album": "A", "path": to})).contains("overwrite"));
    // a contact sheet in the inks of a printer, with names
    let o = d.f.call("photo", json!({"op": "print", "album": "A", "path": to, "overwrite": true, "columns": 2, "rows": 2, "margin": 15, "profile": PAPER, "dpi": 100}));
    assert_eq!((&o["pages"], &o["paper_mm"]), (&json!(1), &json!([210.0, 297.0])));
    let b = std::fs::read(&to).unwrap();
    assert!(has(&b, "/DeviceCMYK") && has(&b, "/N 4") && !has(&b, "/Width 600"), "at 100 pixels to an inch less is enough");
    let said = pn_interchange::report::pdf::text_of(&b);
    assert!(said.len() == 1 && (0..3).all(|i| said[0].contains(&format!("DSC_000{i}"))) && !said[0].contains("DSC_0003"), "{said:?}");
    // a book: the first on the cover with the name of the album, the two others on one page, square
    d.f.call("photo", json!({"op": "tag", "ids": [c[1]], "title": "Morning"}));
    let o = d.f.call("photo", json!({"op": "print", "album": "A", "path": to, "overwrite": true, "book": true}));
    assert_eq!((&o["pages"], &o["paper_mm"]), (&json!(2), &json!([210.0, 210.0])), "{o}");
    let said = pn_interchange::report::pdf::text_of(&std::fs::read(&to).unwrap());
    assert_eq!(said.iter().map(|p| p.trim().to_string()).collect::<Vec<_>>(), ["A", "Morning\n1"], "{said:?}");
    // one with four stars has a page of its own
    d.f.call("photo", json!({"op": "tag", "ids": [c[2]], "rating": 4}));
    assert_eq!(d.f.call("photo", json!({"op": "print", "album": "A", "path": to, "overwrite": true, "book": true}))["pages"], json!(3));
    assert!(d.f.no("photo", json!({"op": "print", "album": "A", "path": to, "overwrite": true, "book": true, "columns": 2})).contains("contact sheets"));
    for (a, why) in [(json!({"margin": 200}), "0 to 100"), (json!({"margin": 90, "paper": "a6"}), "leave nothing"), (json!({"paper": "a9"}), "a4"), (json!({"paper": "12x14"}), "no paper"), (json!({"space": "srgb", "profile": PAPER}), "not both")] {
        let mut v = json!({"op": "print", "album": "A", "path": to, "overwrite": true});
        a.as_object().unwrap().iter().for_each(|(k, x)| v[k] = x.clone());
        let no = d.f.no("photo", v);
        assert!(no.contains(why), "{a}: {no}");
    }
}
/// While a photo is developed the viewer shows what its camera made of it with the crop cut out (`photo_kept`): that crop, as `get` says it, in shares of the
/// picture; none where more than a crop was done to it (straightened, mirrored), which that picture is not.
#[test]
fn what_stands_in_for_a_photo_is_its_crop_alone() {
    let d = desk("kept");
    let id = wall(&d, "a.jpg", 1.0, 1.0);
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": [id]}));
    let c = o["added"][0]["clip"].as_str().unwrap().to_string();
    let kept = |d: &Desk| {
        let (p, c) = (d.f.app.project(), clip(d, &c));
        let q = p.sequences.values().find(|s| s.clip(c.id).is_some()).unwrap().clone();
        pn_commands::tools::photo_kept(&q, &c, p.media.get(&c.media).unwrap())
    };
    let said = |d: &Desk| {
        let x: Vec<f32> = d.f.call("photo", json!({"op": "get", "ids": [c]}))["photos"][0]["crop"].as_array().unwrap().iter().map(|v| v.as_f64().unwrap() as f32).collect();
        [x[0], x[1], x[0] + x[2], x[1] + x[3]]
    };
    let near = |a: [f32; 4], b: [f32; 4]| a.iter().zip(&b).all(|(a, b)| (a - b).abs() < 2e-3);
    assert_eq!(kept(&d), Some([0.0, 0.0, 1.0, 1.0]));
    // 1200 by 800, square: the middle 800
    d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"aspect": "1:1"}}));
    let k = kept(&d).unwrap();
    assert!(near(k, [1.0 / 6.0, 0.0, 5.0 / 6.0, 1.0]) && near(k, said(&d)), "{k:?} {:?}", said(&d));
    d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"straighten": 3}}));
    assert_eq!(kept(&d), None, "straightened");
    d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"straighten": 0, "flip_h": true}}));
    assert_eq!(kept(&d), None, "mirrored");
    d.f.call("photo", json!({"op": "edit", "ids": [c], "values": {"flip_h": false}}));
    assert!(kept(&d).is_some_and(|k| near(k, said(&d))));
}
