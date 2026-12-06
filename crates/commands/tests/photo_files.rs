//! Files that are made of photos: each photo replaces what was made of itself, and nothing of another one. And what stands in the files of photos of what people and
//! cameras say of them.
mod cutting;
mod photos;
use photos::*;
use pn_media::{Image, ImageFormat};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn call(d: &Desk, v: Value) -> Value {
    d.f.call("photo", v)
}
fn paths(o: &Value) -> Vec<PathBuf> {
    o["photos"].as_array().unwrap().iter().map(|p| PathBuf::from(p["path"].as_str().unwrap())).collect()
}
fn name(p: &Path) -> String {
    p.file_name().unwrap().to_string_lossy().into_owned()
}
fn same(a: &Path, b: &Image) -> bool {
    let a = pn_media::load_image(a).unwrap();
    a.px.iter().zip(&b.px).all(|(x, y)| (0..3).all(|k| (x[k] - y[k]).abs() < 0.02))
}
/// Photos of three scenes; those of one name lie in folders of their own.
fn desk_of(test: &str, names: &[&str]) -> (Desk, Vec<String>) {
    let mut d = desk(test);
    let dir = d.dir.clone();
    let mut ids = vec![];
    for (i, n) in names.iter().enumerate() {
        let e = Desk { f: d.f, dir: dir.join(format!("card{i}")) };
        std::fs::create_dir_all(&e.dir).unwrap();
        ids.push(e.photo(n, Taken { at: 700 * i as u32, scene: i as u32, ..USUAL }));
        d = Desk { f: e.f, dir: dir.clone() }
    }
    let o = call(&d, json!({"op": "album", "name": "A", "ids": ids}));
    let clips = o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().into()).collect();
    (d, clips)
}
/// Numbers of names are counted anew by every export: one photo that is exported again keeps the number that it had.
#[test]
fn a_photo_that_is_exported_again_keeps_its_number() {
    let (d, c) = desk_of("files-n", &["a.jpg", "b.jpg", "c.jpg"]);
    let out = |ids: Value| paths(&call(&d, json!({"op": "export", "ids": ids, "folder": d.dir.join("out"), "name": "trip_{n}", "format": "png", "space": "srgb", "overwrite": true})));
    let all = out(json!(c));
    assert_eq!(all.iter().map(|p| name(p)).collect::<Vec<_>>(), ["trip_0001.png", "trip_0002.png", "trip_0003.png"]);
    let was = pn_media::load_image(&all[0]).unwrap();
    call(&d, json!({"op": "edit", "ids": [c[1]], "values": {"exposure": 1.0}}));
    assert_eq!(out(json!([c[1]])), [all[1].clone()], "its own earlier export is replaced");
    assert!(same(&all[0], &was), "the export of another photo was replaced");
    assert_eq!(std::fs::read_dir(d.dir.join("out")).unwrap().count(), 3);
    // in another order each is where it was
    assert_eq!(out(json!([c[2], c[0]])), [all[2].clone(), all[0].clone()]);
}
/// Two photos of one name, exported one after the other and without `overwrite`; a third one of another project.
#[test]
fn a_name_that_another_photo_has_is_taken() {
    let (d, c) = desk_of("files-two", &["DSC_0001.jpg", "DSC_0001.jpg"]);
    let to = d.dir.join("out");
    let out = |d: &Desk, c: &String, over: bool| paths(&call(d, json!({"op": "export", "ids": [c], "folder": to, "format": "png", "space": "srgb", "overwrite": over})))[0].clone();
    let a = out(&d, &c[0], false);
    let was = pn_media::load_image(&a).unwrap();
    let b = out(&d, &c[1], false);
    assert_eq!((name(&a).as_str(), name(&b).as_str()), ("DSC_0001.png", "DSC_0001_2.png"));
    assert!(d.f.no("photo", json!({"op": "export", "ids": [c[1]], "folder": to, "format": "png"})).contains("overwrite=true"), "its own is replaced when that is said");
    assert_eq!((out(&d, &c[1], true), out(&d, &c[0], true)), (b.clone(), a.clone()));
    let (e, o) = desk_of("files-other", &["a.jpg", "b.jpg", "DSC_0001.jpg"]);
    let x = out(&e, &o[2], true);
    assert_eq!(name(&x), "DSC_0001_3.png");
    assert!(same(&a, &was), "a photo of another project was written over it");
    // a second one of a photo is another photo
    let two = call(&d, json!({"op": "duplicate", "ids": [c[0]]}))["photos"][0]["clip"].as_str().unwrap().to_string();
    call(&d, json!({"op": "edit", "ids": [two], "values": {"exposure": 1.5}}));
    let y = out(&d, &two, true);
    assert!(y != a && same(&a, &was), "{}", y.display());
    assert_eq!(out(&d, &two, true), y);
}
/// Export again (⌘E) replaces what it wrote itself: what somebody has worked on since stays, and so does a file that was never made of this photo.
#[test]
fn exported_again_nothing_else_is_replaced() {
    let (d, c) = desk_of("files-again", &["a.jpg", "b.jpg"]);
    let to = d.dir.join("out");
    let again = |i: usize| paths(&call(&d, json!({"op": "export", "ids": [c[i]], "folder": to, "format": "png", "space": "srgb", "again": true})))[0].clone();
    let a = again(0);
    let was = std::fs::read(&a).unwrap();
    call(&d, json!({"op": "edit", "ids": [c[0]], "values": {"exposure": 1.0}}));
    assert_eq!((again(0), name(&a).as_str()), (a.clone(), "a.png"));
    assert!(std::fs::read(&a).unwrap() != was);
    // worked on in another program, which keeps the notes of the file
    let mine = [&was[..], b"and more"].concat();
    std::fs::write(to.join("a.png"), &mine).unwrap();
    let b = again(0);
    assert_eq!((name(&b).as_str(), again(0)), ("a_2.png", b.clone()));
    assert!(std::fs::read(&a).unwrap() == mine, "what somebody did to it is gone");
    // a file that says nothing of itself
    std::fs::write(to.join("b.png"), "mine").unwrap();
    assert_eq!(name(&again(1)), "b_2.png");
    assert_eq!(std::fs::read(to.join("b.png")).unwrap(), b"mine");
}
/// Sidecars that go into one folder.
#[test]
fn the_sidecar_of_another_photo_stays() {
    let (d, c) = desk_of("files-side", &["DSC_0001.jpg", "DSC_0001.jpg"]);
    let to = d.dir.join("sidecars");
    call(&d, json!({"op": "tag", "ids": [c[0]], "rating": 4}));
    call(&d, json!({"op": "sidecar_write", "ids": [c[0]], "folder": to}));
    let e = d.f.no("photo", json!({"op": "sidecar_write", "ids": [c[1]], "folder": to}));
    assert!(e.contains("another photo"), "{e}");
    assert!(std::fs::read_to_string(to.join("DSC_0001.xmp")).unwrap().contains("xmp:Rating=\"4\""));
    call(&d, json!({"op": "tag", "ids": [c[0]], "rating": 5}));
    call(&d, json!({"op": "sidecar_write", "ids": [c[0]], "folder": to}));
    assert!(std::fs::read_to_string(to.join("DSC_0001.xmp")).unwrap().contains("xmp:Rating=\"5\""));
}
/// A JPEG with a packet of XMP in it, as cameras and other programs write them.
fn with_xmp(d: &Desk, name: &str, inside: &str) -> PathBuf {
    let px = (0..64 * 48).map(|i| [(i % 64) as f32 / 64.0, 0.4, 0.3, 1.0]).collect();
    let j = pn_media::encode_said(Image { w: 64, h: 48, px, color_space: "srgb".into() }, ImageFormat::Jpeg, 1.0, Some(&Default::default()), None).unwrap();
    let x = format!(r#"<x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmlns:dc="http://purl.org/dc/elements/1.1/">{inside}</rdf:Description></rdf:RDF></x:xmpmeta>"#);
    let seg = [b"http://ns.adobe.com/xap/1.0/\0", x.as_bytes()].concat();
    let p = d.dir.join(name);
    std::fs::write(&p, [&j[..2], &[0xff, 0xe1], &((seg.len() + 2) as u16).to_be_bytes(), &seg, &j[2..]].concat()).unwrap();
    p
}
/// A sidecar of another program with two stars.
fn sidecar(d: &Desk) -> PathBuf {
    let p = d.dir.join("two stars.xmp");
    std::fs::write(&p, r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Other"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="2"/></rdf:RDF></x:xmpmeta>"#).unwrap();
    p
}
/// Stars that a camera gave and colours of other programs come in from the file itself; words that cameras fill in are nobody's, and what was said here goes before.
#[test]
fn what_stands_in_the_file_comes_along() {
    let d = desk("files-xmp");
    let files = [
        with_xmp(&d, "a.jpg", r#"<xmp:Rating>3</xmp:Rating><xmp:Label>Green</xmp:Label><dc:description><rdf:Alt><rdf:li xml:lang="x-default">default</rdf:li></rdf:Alt></dc:description>"#),
        with_xmp(&d, "b.jpg", r#"<xmp:Rating>-1</xmp:Rating><dc:description><rdf:Alt><rdf:li xml:lang="x-default">On the beach</rdf:li></rdf:Alt></dc:description>"#),
        with_xmp(&d, "c.jpg", "<xmp:Rating>2</xmp:Rating>"),
        with_xmp(&d, "d.jpg", "<xmp:Rating>0</xmp:Rating>"),
    ];
    let ids: Vec<String> = d.f.call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().into()).collect();
    d.f.call("photo", json!({"op": "tag", "ids": [ids[2]], "rating": 5}));
    call(&d, json!({"op": "album", "name": "A", "ids": ids}));
    let says = || {
        let p = d.f.app.project();
        let of = |n: &str| p.media.values().find(|m| m.name == n).map(|m| (m.rating, m.label, m.notes.clone())).unwrap();
        ["a.jpg", "b.jpg", "c.jpg", "d.jpg"].map(of)
    };
    use pn_model::LabelColor as L;
    let want = [(3, L::Green, String::new()), (-1, L::None, "On the beach".into()), (5, L::None, String::new()), (0, L::None, String::new())];
    assert_eq!(says(), want);
    // asked for again it goes before nothing that was said here
    call(&d, json!({"op": "tag", "ids": [ids[0]], "rating": 0}));
    let o = call(&d, json!({"op": "sidecar_read", "album": "A"}));
    println!("{o}");
    assert_eq!((says()[0].0, says()[2].0), (3, 5));
    // and what its file calls rejected is not exported
    let o = call(&d, json!({"op": "export", "album": "A", "folder": d.dir.join("out"), "format": "jpeg"}));
    assert_eq!((paths(&o).len(), o["switched_off"].as_array().unwrap().len()), (3, 1));
    let b = o["switched_off"][0]["clip"].clone();
    assert!(d.f.no("photo", json!({"op": "export", "ids": [b], "folder": d.dir.join("out"), "format": "png"})).contains("switched off"));
    // the other program takes it back
    std::fs::write(d.dir.join("b.xmp"), std::fs::read_to_string(sidecar(&d)).unwrap()).unwrap();
    call(&d, json!({"op": "sidecar_read", "ids": [b]}));
    assert_eq!((says()[1].0, paths(&call(&d, json!({"op": "export", "ids": [b], "folder": d.dir.join("out"), "format": "png"}))).len()), (2, 1));
}
/// Colour fringes of a lens: what is added or reset now is taken back in the present way, a film of before keeps the way that it was made with, and photographs that were
/// developed in between keep theirs.
#[test]
fn fringes_of_before_are_taken_back_as_before() {
    use pn_model::{Project, schemas};
    let d = desk("files-fringes");
    let c = d.album(&[USUAL]);
    call(&d, json!({"op": "edit", "ids": [c[0]], "values": {"purple_fringe": 60}}));
    let fx = d.f.call("fx", json!({"op": "add", "target": d.f.clip, "type": "chromatic_correction", "values": {"purple": 40}}))["fx"][0].clone();
    // the way of the film, and that of the photo
    let ways = |p: &Project| {
        let s = schemas::video_fx("chromatic_correction").unwrap();
        let of = |album: bool| p.sequences.values().filter(|q| q.album == album).flat_map(|q| &q.video).flat_map(|t| &t.clips).flat_map(|c| &c.fx).map(|e| e.params.float(s, "method", pn_base::Time::ZERO) as i32).collect::<Vec<_>>();
        (of(false), of(true))
    };
    assert_eq!(ways(&d.f.app.project()), (vec![1], vec![1]));
    d.f.call("fx", json!({"op": "reset", "fx": fx}));
    assert_eq!(ways(&d.f.app.project()), (vec![1], vec![1]));
    fn forget(v: &mut Value) {
        match v {
            Value::Object(o) => {
                if o.get("type") == Some(&json!("chromatic_correction")) {
                    o["params"].as_object_mut().unwrap().remove("method").unwrap();
                }
                o.values_mut().for_each(forget)
            }
            Value::Array(a) => a.iter_mut().for_each(forget),
            _ => {}
        }
    }
    let mut file = serde_json::to_value(&*d.f.app.project()).unwrap();
    forget(&mut file);
    for (minor, want) in [(6, (vec![0], vec![0])), (7, (vec![0], vec![1]))] {
        file["minor"] = json!(minor);
        let p = pn_model::serialize::project_from_str(&file.to_string(), None).unwrap();
        assert_eq!(ways(&p), want, "a file of 1.{minor}");
    }
}
/// A photo of more pixels than are read at a time comes out whole, cropped and made smaller: no row is missing, twice there, or beside its place.
#[test]
fn a_large_photo_is_whole() {
    let d = desk("files-large");
    let (w, h) = (3000u32, 2200u32);
    // (each row and each column is another one)
    let at = |x: u32, y: u32| [0.1 + 0.8 * (x % 601) as f32 / 600.0, 0.1 + 0.8 * (y % 701) as f32 / 700.0, 0.2 + 0.5 * ((x / 50 + y / 50) % 2) as f32, 1.0];
    let p = d.dir.join("large.png");
    pn_media::save_image(&p, &Image { w, h, px: (0..w * h).map(|i| at(i % w, i / w)).collect(), color_space: "srgb".into() }, ImageFormat::Png16, 1.0).unwrap();
    let m = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let c = call(&d, json!({"op": "album", "name": "A", "ids": [m]}))["added"][0]["clip"].clone();
    let out = |more: Value| {
        let mut a = json!({"op": "export", "ids": [c], "folder": d.dir.join("out"), "format": "png", "space": "srgb", "metadata": "none", "overwrite": true});
        a.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        pn_media::load_image(&paths(&call(&d, a))[0]).unwrap()
    };
    let off = |i: &Image, want: &dyn Fn(u32, u32) -> [f32; 4]| i.px.iter().enumerate().map(|(k, p)| { let t = want(k as u32 % i.w, k as u32 / i.w); (0..3).map(|c| (p[c] - t[c]).abs()).fold(0.0, f32::max) }).fold(0.0, f32::max);
    let i = out(json!({}));
    assert_eq!((i.w, i.h), (w, h));
    assert!(off(&i, &at) < 0.003, "{}", off(&i, &at));
    // half as large: the mean of four pixels, in light
    let tf = pn_color::Transfer::Srgb;
    let half = |x: u32, y: u32| std::array::from_fn(|c| tf.encode([(0, 0), (1, 0), (0, 1), (1, 1)].iter().map(|o| tf.decode(at(2 * x + o.0, 2 * y + o.1)[c] as f64)).sum::<f64>() / 4.0) as f32);
    let i = out(json!({"within": {"long": 1500}}));
    assert_eq!((i.w, i.h), (w / 2, h / 2));
    assert!(off(&i, &half) < 0.004, "{}", off(&i, &half));
    // a part of it, and one that something is done to in memory
    call(&d, json!({"op": "edit", "ids": [c], "values": {"crop": [0.1, 0.05, 0.8, 0.9]}}));
    let part = |x: u32, y: u32| at(x + 300, y + 110);
    let i = out(json!({}));
    assert_eq!((i.w, i.h), (2400, 1980));
    assert!(off(&i, &part) < 0.003, "{}", off(&i, &part));
    let i = out(json!({"format": "tiff", "sharpen": "screen", "sharpness": 0}));
    assert!(off(&i, &part) < 0.003, "{}", off(&i, &part));
}
