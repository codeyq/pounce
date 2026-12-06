//! Photographs found, put in order, given the settings of another one, taken back to how they came in, doubled; and what sidecars say of them.
mod cutting;
mod photos;
use photos::*;
use pn_media::Image;
use serde_json::{Value, json};

fn apart(a: &Image, b: &Image) -> f32 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.px.iter().zip(&b.px).map(|(x, y)| (0..3).map(|k| (x[k] - y[k]).abs()).fold(0.0, f32::max)).fold(0.0, f32::max)
}
/// A burst of three, a photo, a burst of two.
fn day() -> Vec<Taken> {
    let mut v: Vec<Taken> = (0..3).map(|i| Taken { at: i, moved: 0.02 * i as f32, ..USUAL }).collect();
    v.push(Taken { at: 200, scene: 1, ..USUAL });
    v.extend((0..2).map(|i| Taken { at: 400 + i, scene: 2, moved: 0.01 * i as f32, ..USUAL }));
    v
}
fn names(o: &Value) -> Vec<String> {
    o["photos"].as_array().unwrap().iter().map(|p| p["name"].as_str().unwrap()[4..8].trim_start_matches('0').to_string()).map(|n| if n.is_empty() { "0".into() } else { n }).collect()
}
fn list(d: &Desk, more: Value) -> Value {
    let mut a = json!({"op": "list", "album": "A"});
    more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
    d.f.call("photo", a)
}
fn state(d: &Desk) -> String {
    serde_json::to_string(&*d.f.app.project()).unwrap()
}
#[test]
fn photos_are_found_and_put_in_order() {
    let d = desk("find");
    let clips = d.album(&day());
    let find = |t: &str| names(&list(&d, json!({"text": t})));
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    assert_eq!(find("edited:yes"), [""; 0]);
    d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": 0.5}}));
    assert_eq!(find("edited:yes"), ["0", "1", "2"], "a set is edited together");
    d.f.call("photo", json!({"op": "edit", "ids": [clips[3]], "values": {"crop": [0.1, 0.1, 0.5, 0.5]}}));
    assert_eq!(find("edited:yes -set:yes"), ["3"]);
    assert_eq!(find("set:3"), ["0", "1", "2"]);
    assert_eq!(find("set:no"), ["3"]);
    assert_eq!(find("set:>=2").len(), 5);
    assert_eq!(find("album:a").len(), 6);
    assert_eq!(find("album:b").len(), 0);
    for (i, r) in [(1, 4), (3, 5), (4, 2)] {
        d.f.call("photo", json!({"op": "tag", "ids": [clips[i]], "rating": r}));
    }
    assert_eq!(find("rating:>=4"), ["1", "3"]);
    assert_eq!(names(&list(&d, json!({"order": "rating"}))), ["3", "1", "4", "0", "2", "5"]);
    assert_eq!(names(&list(&d, json!({"order": "name", "reverse": true}))), ["5", "4", "3", "2", "1", "0"]);
    assert_eq!(names(&list(&d, json!({"order": "taken"}))), ["0", "1", "2", "3", "4", "5"]);
    // of a set the one with most stars stands in front, where the set begins
    let o = list(&d, json!({"folded": true}));
    assert_eq!(names(&o), ["1", "3", "4"]);
    assert_eq!((&o["photos"][0]["behind"], o["photos"][1].get("behind"), &o["photos"][2]["behind"]), (&json!(2), None, &json!(1)));
    // one that was rejected does not
    d.f.call("edit", json!({"op": "disable", "clips": [clips[1]], "timeline": "A"}));
    let o = list(&d, json!({"folded": true}));
    assert_eq!(names(&o), ["0", "3", "4"]);
    assert!(list(&d, json!({}))["photos"][1]["rejected"] == true);
    // smart bins and the pool ask the same
    assert_eq!(d.f.call("media_get", json!({"text": "edited:yes kind:still"}))["total"], 4);
    assert!(d.f.no("photo", json!({"op": "list", "order": "colour"})).contains("album, taken"));
}
#[test]
fn settings_go_to_other_photos_and_their_sets() {
    let d = desk("paste");
    let clips = d.album(&day());
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    let was = d.out("was");
    // what each would be by itself
    let look = json!({"exposure": 0.7, "saturation": -50, "clarity": 60});
    d.f.call("photo", json!({"op": "edit", "album": "A", "values": look}));
    let all = d.out("all");
    d.f.undo();
    d.f.call("photo", json!({"op": "edit", "ids": [clips[3]], "values": look}));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[3]], "values": {"crop": [0.0, 0.0, 0.5, 0.5]}}));
    let before = state(&d);
    let o = d.f.call("photo", json!({"op": "paste", "ids": [clips[1]], "from": clips[3]}));
    assert_eq!(o["changed_with_their_group"], json!([clips[0], clips[2]]), "{o}");
    let now = d.out("pasted");
    for i in 0..3 {
        assert!(apart(&now[i].0, &all[i].0) < 0.002, "photo {i} has it: {}", apart(&now[i].0, &all[i].0));
        assert!(apart(&now[i].0, &was[i].0) > 0.02, "photo {i} can be told")
    }
    for i in 4..6 {
        assert!(apart(&now[i].0, &was[i].0) < 0.002, "photo {i} was not meant")
    }
    assert_eq!((now[1].0.w, now[3].0.w), (600, 300), "the crop stays where it was made");
    d.f.undo();
    assert_eq!(state(&d), before, "one step");
    // groups of settings: the light alone
    d.f.call("photo", json!({"op": "paste", "ids": [clips[4]], "from": clips[3], "what": ["light"]}));
    let p = d.f.app.project();
    let id = pn_commands::id_of(&json!(clips[4])).unwrap();
    let set = p.sequences.values().find_map(|s| s.clip(id)).unwrap().group;
    let g = p.groups.iter().find(|g| g.id == set).unwrap();
    let n = &g.post.as_ref().unwrap().nodes[0];
    let v = |k: &str| n.params.f(pn_model::schemas::node(), pn_model::schemas::node().find(k).unwrap(), pn_base::Time::ZERO);
    assert_eq!((v("exposure"), v("saturation"), g.fx.len()), (0.7, 1.0, 0));
    // one photo of a set alone, and its crop
    d.f.call("photo", json!({"op": "paste", "ids": [clips[0]], "from": clips[3], "alone": true, "what": ["all"]}));
    let now = d.out("alone");
    assert_eq!(now[0].0.w, 300);
    assert!(apart(&now[1].0, &was[1].0) < 0.002 && apart(&now[2].0, &was[2].0) < 0.002);
    assert!(d.f.no("photo", json!({"op": "paste", "ids": [clips[0]], "from": clips[3], "what": ["brightness"]})).contains("light, color"));
    assert!(d.f.no("photo", json!({"op": "paste", "ids": [clips[0]], "from": "clip:99999"})).contains("is in no album"));
}
/// What was copied is pasted as it was when it was copied, also what its set had.
#[test]
fn what_was_copied_is_pasted() {
    let d = desk("copied");
    let clips = d.album(&day());
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    assert!(d.f.no("photo", json!({"op": "paste", "ids": [clips[3]]})).contains("edit(op=copy"));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": 1.0, "vignette": 40}}));
    d.f.call("edit", json!({"op": "copy", "clips": [clips[2]], "timeline": "A"}));
    let want = d.out("set");
    d.f.call("photo", json!({"op": "reset", "ids": [clips[0]]}));
    let was = d.out("reset");
    assert!(apart(&was[0].0, &want[0].0) > 0.05, "it was taken back");
    d.f.call("photo", json!({"op": "paste", "ids": [clips[2]]}));
    let now = d.out("again");
    for i in 0..3 {
        assert!(apart(&now[i].0, &want[i].0) < 0.002, "photo {i}")
    }
}
#[test]
fn photos_go_back_to_how_they_came_in() {
    let d = desk("reset");
    // the middle of the burst is evened: that is how it came in
    let mut v = day();
    v[1].shutter = 500;
    let clips = d.album(&v);
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    let was = d.out("was");
    d.f.call("photo", json!({"op": "edit", "album": "A", "values": {"exposure": 0.5, "grain": 50, "highlights": 30}}));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "alone": true, "values": {"contrast": 30}}));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "values": {"straighten": 5}}));
    let before = state(&d);
    d.f.call("photo", json!({"op": "reset", "ids": [clips[1]], "what": ["frame"]}));
    assert_eq!(d.out("frame")[1].0.w, 600);
    d.f.undo();
    assert_eq!(state(&d), before);
    d.f.call("photo", json!({"op": "reset", "album": "A"}));
    d.f.call("photo", json!({"op": "reset", "ids": [clips[1]], "alone": true}));
    for (i, x) in d.out("now").iter().enumerate() {
        assert!(apart(&x.0, &was[i].0) < 0.002, "photo {i}: {}", apart(&x.0, &was[i].0))
    }
    assert_eq!(names(&list(&d, json!({"text": "edited:yes"}))), [""; 0]);
}
/// What "before" shows: the photo as it came in, with the frame that it has now; the evened exposure stays.
#[test]
fn before_is_how_it_came_in() {
    let d = desk("before");
    let mut v = day();
    v[1].shutter = 500;
    let clips = d.album(&v);
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    let was = d.out("was");
    d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "values": {"exposure": 1.0, "clarity": 50}}));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "alone": true, "values": {"saturation": -80}}));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[1]], "values": {"crop": [0.0, 0.0, 0.5, 1.0]}}));
    let p = d.f.app.project();
    let id = pn_commands::id_of(&json!(clips[1])).unwrap();
    let q = p.sequences.values().find(|s| s.clip(id).is_some()).unwrap().id;
    let before = pn_commands::tools::photo_copy::before(&p, q, id).unwrap();
    d.f.app.engine.doc.edit("before", "", |p| { *p = before.clone(); Ok(()) }).unwrap();
    let now = d.out("now");
    assert_eq!(now[1].0.w, 300);
    let (w, h) = (300usize, now[1].0.h as usize);
    let off = (0..h).flat_map(|y| (0..w - 2).map(move |x| (x, y))).map(|(x, y)| (now[1].0.px[y * w + x][1] - was[1].0.px[y * 600 + x][1]).abs()).fold(0.0, f32::max);
    assert!(off < 0.01, "{off}");
}
/// A second one lies right behind the first, looks the same, and is changed by itself.
#[test]
fn a_photo_is_doubled() {
    let d = desk("double");
    let clips = d.album(&day());
    d.f.call("photo", json!({"op": "group", "album": "A"}));
    d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": 0.6, "texture": 50}}));
    let was = d.out("was");
    let o = d.f.call("photo", json!({"op": "duplicate", "ids": [clips[1], clips[3]]}));
    assert_eq!(names(&list(&d, json!({}))), ["0", "1", "1", "2", "3", "3", "4", "5"]);
    let new = o["photos"][0]["clip"].as_str().unwrap();
    let now = d.out("now");
    assert!(apart(&now[2].0, &was[1].0) < 0.002, "{}", apart(&now[2].0, &was[1].0));
    d.f.call("photo", json!({"op": "edit", "ids": [new], "values": {"exposure": -1.0}}));
    let last = d.out("last");
    assert!(apart(&last[2].0, &now[2].0) > 0.05 && apart(&last[1].0, &now[1].0) < 0.002 && apart(&last[0].0, &now[0].0) < 0.002);
    d.f.call("photo", json!({"op": "edit", "ids": [clips[0]], "values": {"exposure": -1.0}}));
    assert!(apart(&d.out("set")[2].0, &last[2].0) < 0.002, "it is in no set");
}
#[test]
fn sidecars_go_out_and_come_back() {
    let d = desk("sidecar");
    let clips = d.album(&day());
    d.f.call("photo", json!({"op": "tag", "ids": [clips[0]], "rating": 4, "color": "orange", "add": ["沙丘", "a & b"], "notes": "Morning", "title": "Dunes", "artist": "N", "copyright": "© N"}));
    let o = d.f.call("photo", json!({"op": "sidecar_write", "ids": [clips[0]]}));
    let f = std::path::PathBuf::from(o["photos"][0]["path"].as_str().unwrap());
    assert_eq!(f, d.dir.join("DSC_0000.xmp"));
    let text = std::fs::read_to_string(&f).unwrap();
    assert!(text.contains("xmp:Rating=\"4\"") && text.contains("xmp:Label=\"Red\"") && text.contains("<rdf:li>沙丘</rdf:li>"), "{text}");
    // it is written again when something changed, and in another session too
    d.f.call("photo", json!({"op": "tag", "ids": [clips[0]], "rating": 5}));
    d.f.call("photo", json!({"op": "sidecar_write", "ids": [clips[0]]}));
    assert!(std::fs::read_to_string(&f).unwrap().contains("xmp:Rating=\"5\""));
    assert!(pn_media::recorded_by(&f).is_none());
    // the photo comes into another project with what was said of it
    let next = desk("sidecar next");
    let m = next.f.call("media_import", json!({"paths": [d.dir.join("DSC_0000.jpg")]}))["imported"][0]["id"].clone();
    next.f.call("photo", json!({"op": "album", "name": "A", "ids": [m]}));
    let p = next.f.app.project();
    let m = p.media.values().find(|m| m.name == "DSC_0000.jpg").unwrap();
    assert_eq!((m.rating, m.keywords.clone(), m.notes.as_str(), m.field("title"), m.field("copyright")), (5, vec!["沙丘".to_string(), "a & b".into()], "Morning", "Dunes", "© N"));
    assert_eq!(m.label, pn_model::LabelColor::Orange);
    // what another program wrote is read, and stays as it is
    let theirs = r#"<x:xmpmeta xmlns:x="adobe:ns:meta/" x:xmptk="Other"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:xmp="http://ns.adobe.com/xap/1.0/" xmp:Rating="2"/></rdf:RDF></x:xmpmeta>"#;
    let f = d.dir.join("DSC_0001.xmp");
    std::fs::write(&f, theirs).unwrap();
    let o = d.f.call("photo", json!({"op": "sidecar_read", "ids": [clips[1], clips[2]]}));
    assert_eq!((&o["photos"][0]["changed"], o["without"].as_array().unwrap().len()), (&json!(["rating"]), 1));
    let e = d.f.no("photo", json!({"op": "sidecar_write", "ids": [clips[1]]}));
    assert!(e.contains("another program"), "{e}");
    assert_eq!(std::fs::read_to_string(&f).unwrap(), theirs);
    let to = d.dir.join("beside");
    d.f.call("photo", json!({"op": "sidecar_write", "ids": [clips[1]], "folder": to}));
    assert!(to.join("DSC_0001.xmp").is_file());
}
/// Sharper for what it is seen on, with the watermark of renders at the size of the file, and by presets: several at once, each in a folder of its own.
#[test]
fn exports_by_presets() {
    let d = desk("presets");
    d.album(&[USUAL]);
    let go = |more: Value| {
        let mut a = json!({"op": "export", "album": "A", "folder": d.dir.join("out"), "format": "png", "space": "srgb", "overwrite": true});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        let o = d.f.call("photo", a);
        pn_media::load_image(std::path::Path::new(o["photos"][0]["path"].as_str().unwrap())).unwrap()
    };
    let plain = go(json!({}));
    let s = go(json!({"sharpen": "screen"}));
    let p = go(json!({"sharpen": "paper", "sharpness": 100}));
    assert!(apart(&s, &plain) > 0.005 && apart(&p, &plain) > apart(&s, &plain), "{} {}", apart(&s, &plain), apart(&p, &plain));
    // the mark is where it was asked for, light and half seen; everywhere else the photo is untouched
    let m = go(json!({"watermark": "© POUNCE", "watermark_position": "bottom_right", "watermark_opacity": 50, "watermark_size": 30}));
    let part = |i: &Image, x0: f32, y0: f32, x1: f32, y1: f32| {
        let (w, h) = (i.w as f32, i.h as f32);
        let at = |x: usize, y: usize| (0..3).map(|k| i.px[y * i.w as usize + x][k] - plain.px[y * i.w as usize + x][k]).fold(0.0, |a: f32, b| if b.abs() > a.abs() { b } else { a });
        ((y0 * h) as usize..(y1 * h) as usize).flat_map(|y| ((x0 * w) as usize..(x1 * w) as usize).map(move |x| (x, y))).map(|(x, y)| at(x, y)).fold((0f32, 0f32), |a, b| (a.0.min(b), a.1.max(b)))
    };
    let (lo, hi) = part(&m, 0.5, 0.75, 1.0, 1.0);
    assert!(hi > 0.15 && hi < 0.75, "{lo} {hi}");
    assert_eq!(part(&m, 0.0, 0.0, 0.5, 0.5), (0.0, 0.0));
    let e = d.f.no("photo", json!({"op": "export", "album": "A", "folder": d.dir.join("no"), "watermark": "/nowhere/mark.png"}));
    assert!(e.contains("mark.png"), "{e}");
    // presets
    let e = d.f.no("photo", json!({"op": "export_save", "preset": "Mine", "values": {"formt": "png"}}));
    assert!(e.contains("format"), "{e}");
    d.f.call("photo", json!({"op": "export_save", "preset": "Mine", "values": {"format": "png", "within": {"long": 300}, "sharpen": "screen", "name": "{name}_s"}}));
    let all = d.f.call("photo", json!({"op": "export_presets"}));
    assert!(all["presets"].as_array().unwrap().iter().any(|p| p["preset"] == "Mine" && p["own"] == true && p["values"]["within"]["long"] == 300));
    let o = d.f.call("photo", json!({"op": "export", "album": "A", "folder": d.dir.join("two"), "presets": ["Mine", "full"]}));
    let files: Vec<&str> = o["exports"].as_array().unwrap().iter().map(|e| e["photos"][0]["path"].as_str().unwrap()).collect();
    assert!(files[0].ends_with("two/Mine/DSC_0000_s.png") && files[1].ends_with("two/Full size/DSC_0000.jpg"), "{files:?}");
    assert_eq!(pn_media::load_image(std::path::Path::new(files[0])).unwrap().w, 300);
    d.f.call("photo", json!({"op": "export_remove", "preset": "Mine"}));
    assert!(d.f.no("photo", json!({"op": "export", "album": "A", "folder": d.dir.join("two"), "presets": ["Mine"]})).contains("full"));
}
/// A card that comes back with what was copied from it: only what is new is offered, also under other names.
#[test]
fn what_is_here_is_not_taken_twice() {
    let d = desk("incoming");
    d.album(&[USUAL, Taken { at: 5, scene: 1, ..USUAL }]);
    let card = d.dir.join("CARD/DCIM/100NIKON");
    std::fs::create_dir_all(&card).unwrap();
    std::fs::copy(d.dir.join("DSC_0000.jpg"), card.join("_DSC9000.jpg")).unwrap();
    std::fs::copy(d.dir.join("DSC_0001.jpg"), card.join("DSC_0001.jpg")).unwrap();
    let other = desk("incoming other");
    other.album(&[Taken { at: 9, scene: 2, ..USUAL }]);
    std::fs::copy(other.dir.join("DSC_0000.jpg"), card.join("DSC_0000.jpg")).unwrap();
    let o = d.f.call("photo", json!({"op": "incoming", "folder": d.dir.join("CARD")}));
    assert_eq!((&o["new_count"], &o["here_count"]), (&json!(1), &json!(2)), "{o}");
    assert!(o["new"][0].as_str().unwrap().ends_with("DSC_0000.jpg"), "the same name, another photo: {o}");
}
/// What is on a card and nowhere else is not here, also when somebody looked at it from the card; nor is a photo whose copy is gone. In a folder of a disk that stays it is.
#[test]
fn what_is_on_the_card_alone_is_not_here() {
    let d = desk("card alone");
    d.photo("DSC_0000.jpg", USUAL);
    let card = d.dir.join("CARD/DCIM/100NIKON");
    std::fs::create_dir_all(&card).unwrap();
    pn_base::sys::pretend_volume(&d.dir.join("CARD"), Some("a card"));
    std::fs::create_dir_all(d.dir.join("folder")).unwrap();
    std::fs::copy(d.dir.join("DSC_0000.jpg"), card.join("DSC_0101.jpg")).unwrap();
    std::fs::copy(d.dir.join("DSC_0000.jpg"), d.dir.join("folder/a.jpg")).unwrap();
    std::fs::remove_file(d.dir.join("DSC_0000.jpg")).unwrap();
    let here = |f: &str| d.f.call("photo", json!({"op": "incoming", "folder": d.dir.join(f)}))["here_count"].as_u64().unwrap();
    assert_eq!((here("CARD"), here("folder")), (0, 0));
    d.f.call("media_import", json!({"paths": [card.join("DSC_0101.jpg")]}));
    assert_eq!((here("CARD"), here("CARD/DCIM/100NIKON"), here("folder")), (0, 0, 0), "only the card has it");
    d.f.call("media_import", json!({"paths": [d.dir.join("folder/a.jpg")]}));
    assert_eq!((here("CARD"), here("CARD/DCIM/100NIKON"), here("folder")), (1, 1, 1));
    std::fs::remove_file(d.dir.join("folder/a.jpg")).unwrap();
    assert_eq!(here("CARD"), 0, "its copy is gone");
}
