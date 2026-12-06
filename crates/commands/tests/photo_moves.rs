//! A photo is as it was developed, whatever comes by: another project that is brought in, duplicates that are looked for.
mod cutting;
mod photos;
use photos::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_media::Image;
use serde_json::{Value, json};
use std::path::Path;
use std::sync::Arc;

fn apart(a: &Image, b: &Image) -> f32 {
    if (a.w, a.h) != (b.w, b.h) {
        return 9.0;
    }
    a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
fn person() -> Ctx<'static> {
    Ctx { actor: "person", ..Ctx::none() }
}
fn clips(o: &Value) -> Vec<String> {
    o["added"].as_array().unwrap().iter().map(|c| c["clip"].as_str().unwrap().to_string()).collect()
}
fn call(a: &Arc<App>, tool: &str, v: Value) -> Value {
    a.call(&person(), tool, v.clone()).unwrap_or_else(|e| panic!("{tool} {v}: {e:#}")).json
}
/// The photos of an album as they are written, by their file.
fn out(a: &Arc<App>, dir: &Path, album: &str, name: &str) -> Vec<(String, Image)> {
    let o = call(a, "photo", json!({"op": "export", "album": album, "folder": dir.join(name), "format": "png", "space": "srgb", "metadata": "none"}));
    let mut v: Vec<(String, Image)> = o["photos"].as_array().unwrap().iter().map(|p| (p["media"].as_str().unwrap_or("?").to_string(), pn_media::load_image(Path::new(p["path"].as_str().unwrap())).unwrap())).collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}
fn burst() -> Vec<Taken> {
    vec![USUAL, Taken { at: 1, moved: 0.02, ..USUAL }, Taken { at: 500, scene: 1, ..USUAL }, Taken { at: 900, scene: 2, ..USUAL }]
}
fn media(d: &Desk, album: &str) -> Vec<String> {
    d.f.call("photo", json!({"op": "list", "album": album}))["photos"].as_array().unwrap().iter().map(|p| p["media"].as_str().unwrap().to_string()).collect()
}
/// `media_usage op=duplicates` finds what is in the pool twice and `unite` makes one of it. A second copy of a photo is no duplicate: it was made to be developed otherwise.
#[test]
fn a_second_copy_is_no_duplicate() {
    let d = desk("own-duplicates");
    let c = d.album(&burst());
    let second = d.f.call("photo", json!({"op": "duplicate", "ids": [c[2]]}))["photos"][0]["clip"].as_str().unwrap().to_string();
    d.f.call("photo", json!({"op": "edit", "ids": [c[2]], "values": {"exposure": 1.0}}));
    d.f.call("photo", json!({"op": "edit", "ids": [second], "values": {"exposure": -1.0, "saturation": -100}}));
    let a = d.f.app.clone();
    let of = |clip: &str| a.project().sequences.values().flat_map(|s| &s.video).flat_map(|t| &t.clips).find(|x| format!("clip:{}", x.id) == clip).map(|x| format!("media:{}", x.media)).unwrap();
    let (m1, m2) = (of(&c[2]), of(&second));
    d.f.call("photo", json!({"op": "album", "name": "Best", "ids": [m2]}));
    let look = |n: &str| -> Vec<Image> { ["A", "Best"].iter().flat_map(|al| { let mut v = out(&a, &d.dir, al, &format!("{n}-{al}")); v.sort_by(|a, b| a.0.cmp(&b.0)); v }).map(|x| x.1).collect() };
    let was = look("was");
    let dup = d.f.call("media_usage", json!({"op": "duplicates"}));
    let listed = dup["groups"].as_array().unwrap().iter().any(|g| g.as_array().unwrap().iter().any(|x| x["id"] == m2));
    println!("listed as duplicates: {listed}");
    let r = a.call(&person(), "media_usage", json!({"op": "unite", "ids": [m1, m2]}));
    println!("united: {:?}", r.as_ref().map(|o| o.json.clone()).map_err(|e| format!("{e:#}")));
    let mut bad = vec![];
    if r.is_ok() {
        let now = look("now");
        // (every look that was there is there still, in its album)
        let gone = |w: &[Image], n: &[Image]| w.iter().filter(|x| !n.iter().any(|y| apart(x, y) < 0.004)).count();
        let (a1, b1) = (gone(&was[..5], &now[..now.len() - 1]), gone(&was[5..], &now[now.len() - 1..]));
        println!("looks that are gone: {a1} in A, {b1} in Best");
        if a1 + b1 > 0 {
            bad.push(format!("united, {a1} photos of A and {b1} of Best have lost how they were developed"))
        }
    }
    if listed {
        bad.push("a second copy is listed as a duplicate".into())
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// A library that is brought into another project (project_package op=merge, a project that is dropped into an open one): every photo looks as it did, second copies too.
#[test]
fn a_library_comes_into_another_project() {
    let d = desk("own-absorb");
    let c = d.album(&burst());
    let second = d.f.call("photo", json!({"op": "duplicate", "ids": [c[2]]}))["photos"][0]["clip"].as_str().unwrap().to_string();
    d.f.call("photo", json!({"op": "edit", "ids": [c[2]], "values": {"exposure": 1.0}}));
    d.f.call("photo", json!({"op": "edit", "ids": [second], "values": {"exposure": -1.0, "saturation": -100}}));
    let a = d.f.app.clone();
    let m2 = a.project().sequences.values().flat_map(|s| &s.video).flat_map(|t| &t.clips).find(|x| format!("clip:{}", x.id) == second).map(|x| format!("media:{}", x.media)).unwrap();
    d.f.call("photo", json!({"op": "album", "name": "Best", "ids": [m2]}));
    let looks = |a: &Arc<App>, al: &str, n: &str| out(a, &d.dir, al, n).into_iter().map(|x| x.1).collect::<Vec<_>>();
    let (wa, wb) = (looks(&a, "A", "was-a"), looks(&a, "Best", "was-b"));
    let f = d.dir.join("library.pounce");
    // (the same as a file of a bin, which the window opens)
    let bin = call(&a, "media_set", json!({"op": "bin_create", "name": "Trip"}));
    let bin = format!("bin:{}", bin["bin"]);
    let albums: Vec<String> = a.project().sequences.values().filter(|s| s.album).map(|s| format!("timeline:{}", s.id)).collect();
    call(&a, "media_set", json!({"op": "bin_move", "ids": albums, "bin": bin}));
    let g = d.dir.join("trip.pouncebin");
    call(&a, "bin_file", json!({"op": "export", "bin": bin, "path": g}));
    call(&a, "project", json!({"op": "save", "path": f}));
    let mut bad = vec![];
    // into an empty one, and into one that has the photos already, developed otherwise
    for what in ["an empty project", "a bin into an empty project", "one that has the photos"] {
        let b = App::new(Engine::new());
        call(&b, "project", json!({"op": "new", "name": "Other"}));
        let mut own = vec![];
        if what == "one that has the photos" {
            let files: Vec<_> = (0..4).map(|i| d.dir.join(format!("DSC_{i:04}.jpg"))).collect();
            let o = call(&b, "media_import", json!({"paths": files}));
            let ids: Vec<&str> = o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap()).collect();
            let o = call(&b, "photo", json!({"op": "album", "name": "Mine", "ids": ids}));
            call(&b, "photo", json!({"op": "edit", "ids": [clips(&o)[2]], "values": {"saturation": -100, "exposure": 0.5}}));
            own = looks(&b, "Mine", "mine-was");
        }
        let r = match what.starts_with("a bin") {
            true => b.call(&person(), "bin_file", json!({"op": "import", "path": g})),
            false => b.call(&person(), "project_package", json!({"op": "merge", "path": f})),
        };
        if let Err(e) = &r {
            println!("{what}: {e:#}");
            continue;
        }
        let gone = |w: &[Image], n: &[Image]| w.iter().filter(|x| !n.iter().any(|y| apart(x, y) < 0.004)).count();
        let (na, nb) = (looks(&b, "A", &format!("now-a {what}")), looks(&b, "Best", &format!("now-b {what}")));
        let mine = if own.is_empty() { 0 } else { gone(&own, &looks(&b, "Mine", "mine-now")) };
        println!("{what}: looks that are gone: {} of {} in A, {} of {} in Best, {mine} of {} of what was here", gone(&wa, &na), wa.len(), gone(&wb, &nb), wb.len(), own.len());
        if gone(&wa, &na) + gone(&wb, &nb) + mine > 0 {
            bad.push(what)
        }
    }
    assert!(bad.is_empty(), "photos have lost how they were developed, brought into {bad:?}");
}
/// Distortion taken out of a photo that is set upright: what comes in at its edges is cut off, as it is for each of the two alone.
#[test]
fn a_lens_and_perspective_leave_no_black() {
    let d = desk("own-lens");
    let c = d.album(&[Taken { scene: 1, light: 2.0, ..USUAL }]);
    let mut bad = vec![];
    for (i, (v, h, b)) in [(0, 0, -40), (20, 0, 0), (20, 0, -10), (-20, 0, -10), (0, 20, -10), (8, 0, -5), (20, 0, 10)].into_iter().enumerate() {
        d.f.call("photo", json!({"op": "edit", "ids": [c[0]], "values": {"vertical": v, "horizontal": h, "distortion": b}}));
        let i = out(&d.f.app, &d.dir, "A", &format!("lens{i}")).remove(0).1;
        let n = i.px.iter().filter(|p| p[..3].iter().all(|v| *v < 0.06)).count();
        println!("vertical {v}, horizontal {h}, distortion {b}: {n} of {} x {} pixels are none of the photo", i.w, i.h);
        if n > 2 {
            bad.push((v, h, b, n))
        }
        d.f.undo();
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// Two people on one library: Ann develops a photo while Bo puts it into an album of the best. It has one edit afterwards, hers.
#[test]
fn two_people_on_one_photo() {
    let mut bad = vec![];
    for (n, (what, hers, his)) in [
        ("developed / put into a new album", json!({"op": "edit", "values": {"exposure": 1.5}}), "album"),
        ("developed / cropped in another album", json!({"op": "edit", "values": {"exposure": 1.5}}), "crop"),
        ("cropped / put into a new album", json!({"op": "edit", "values": {"crop": [0.1, 0.1, 0.5, 0.5]}}), "album"),
        ("developed / taken out of its album", json!({"op": "edit", "values": {"exposure": 1.5}}), "out"),
    ].into_iter().enumerate() {
        let d = desk(&format!("own-two{n}"));
        let c = d.album(&burst());
        let m = media(&d, "A");
        if his != "out" {
            d.f.call("photo", json!({"op": "album", "name": "Old", "ids": [m[2]]}));
        }
        let file = d.dir.join("library.pounce");
        let ann = d.f.app.clone();
        call(&ann, "project", json!({"op": "save", "path": file}));
        call(&ann, "collab", json!({"op": "share", "name": "Ann"}));
        let bo = App::new(Engine::new());
        let r = bo.call(&person(), "project", json!({"op": "open", "path": file}));
        if let Err(e) = r {
            println!("{what}: Bo cannot open it: {e:#}");
            continue;
        }
        call(&bo, "collab", json!({"op": "share", "name": "Bo"}));
        let mut v = hers.clone();
        v["ids"] = json!([c[2]]);
        call(&ann, "photo", v);
        match his {
            "album" => drop(call(&bo, "photo", json!({"op": "album", "name": "Best", "ids": [m[2]]}))),
            "crop" => drop(call(&bo, "photo", json!({"op": "edit", "ids": [c[2]], "values": {"crop": [0.0, 0.0, 0.5, 0.5]}}))),
            _ => drop(call(&bo, "photo", json!({"op": "album", "album": "A", "take_out": true, "ids": [c[2]]}))),
        }
        println!("{what}: Ann {}", call(&ann, "project", json!({"op": "save"})));
        let o = bo.call(&person(), "project", json!({"op": "save"}));
        println!("{what}: Bo {:?}", o.map(|o| o.json).map_err(|e| format!("{e:#}")));
        let cy = App::new(Engine::new());
        // (as it is on disk, read by a third one)
        let copy = d.dir.join("copy.pounce");
        std::fs::copy(&file, &copy).unwrap();
        call(&cy, "project", json!({"op": "open", "path": copy}));
        if his == "out" {
            call(&cy, "photo", json!({"op": "album", "album": "A", "ids": [m[2]]}));
        }
        for q in cy.project().sequences.values().filter(|s| s.album) {
            println!("{what}: {} has {:?}", q.name, q.video.iter().flat_map(|t| &t.clips).map(|c| (c.media, cy.project().media.get(&c.media).map(|m| m.name.clone()), c.grade.is_some())).collect::<Vec<_>>());
        }
        let one = |album: &str| out(&cy, &d.dir, album, &format!("{album}-x")).into_iter().find(|x| x.0 == m[2]).map(|x| x.1);
        let a = one("A").unwrap();
        for other in ["Old", "Best"] {
            if cy.project().sequences.values().any(|s| s.name == other) {
                let off = one(other).map(|b| apart(&a, &b));
                println!("{what}: A against {other}: {off:?}");
                if off.is_none_or(|o| o > 0.004) {
                    bad.push(format!("{what}: A against {other}"))
                }
            }
        }
        let was = pn_media::load_image(Path::new(&d.dir.join("DSC_0002.jpg"))).unwrap();
        let edited = apart(&a, &was);
        println!("{what}: against the file: {edited}");
        if edited < 0.05 {
            bad.push(format!("{what}: the edit is gone"))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
