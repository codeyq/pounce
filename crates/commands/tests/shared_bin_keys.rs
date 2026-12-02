//! media-shared-bins: a shared bin holds music, logos, LUTs and templates. What one project put into it is in the bin as every other project sees it, with the
//! same metadata, and can be used there: media in the project, a LUT in the list of LUTs, a preset in the library.
mod common;
use common::*;
use pn_model::*;
use serde_json::{Value, json};

fn cube(k: &Kit, name: &str, f: impl Fn([f32; 3]) -> [f32; 3]) -> String {
    let path = k.dir.join(name);
    let mut l = pn_color::Lut::identity(3);
    l.table.iter_mut().for_each(|v| *v = f(*v));
    std::fs::write(&path, l.to_cube()).unwrap();
    path.to_string_lossy().into()
}
fn film(k: &Kit) -> String {
    k.ok("timeline", json!({"op": "create", "name": "T", "rate": "25", "size": [64, 36]}));
    k.ok("place", json!({"source": {"kind": "generator", "generator": "solid", "duration": "1s", "params": {"color": [0.5, 0.3, 0.2, 1.0]}}, "mode": "append"}))["video"][0].as_str().unwrap().to_string()
}
fn pixel(k: &Kit) -> Value {
    k.ok("frame_get", json!({"op": "pixel", "at": "0.2s", "xy": [0.5, 0.5]}))["value"].clone()
}
#[test]
fn luts_and_templates_of_one_project_are_in_the_next() {
    // (a library of its own)
    let _home = pn_base::Home::new();
    let a = empty("shared-keys-a");
    let clip = film(&a);
    let lut = cube(&a, "Warm.cube", |v| [0.2 + 0.7 * v[0], 0.8 * v[1], 0.5 * v[2]]);
    a.ok("lut", json!({"op": "apply", "clips": [clip], "lut": lut}));
    let want = pixel(&a);
    // its name and strength in the library, a preset of one's own with keyframes, a title that comes with Pounce, a logo
    a.ok("library", json!({"op": "set", "keys": [format!("lut:{lut}")], "name": "Warm look", "mix": 0.8}));
    let fx = a.ok("fx", json!({"op": "add", "target": clip, "type": "gaussian_blur", "values": {"radius": 7}}))["fx"][0].clone();
    let own = a.ok("library", json!({"op": "save", "from": fx, "name": "Soft seven"}))["key"].as_str().unwrap().to_string();
    let logo = a.dir.join("logo.png");
    pn_media::save_image(&logo, &pn_media::Image { w: 8, h: 8, px: vec![[1.0, 0.5, 0.0, 1.0]; 64], color_space: "srgb".into() }, pn_media::ImageFormat::Png16, 1.0).unwrap();
    let m = a.ok("media_import", json!({"paths": [logo]}))["imported"][0]["id"].clone();
    a.ok("param_set", json!({"target": m, "values": {"rating": 4, "keywords": "logo"}}));
    a.ok("shared_bin", json!({"op": "create", "bin": "House"}));
    let o = a.ok("shared_bin", json!({"op": "add", "bin": "House", "ids": [m], "keys": [format!("lut:{lut}"), "lut:builtin:teal_orange", own, "title:lower_third"]}));
    assert_eq!(o["added"], 5, "{o}");
    let here = a.ok("shared_bin", json!({"op": "list", "bin": "House"}))["items"].clone();
    // again: what is there is brought up to date and is there once
    assert_eq!(a.ok("shared_bin", json!({"op": "add", "bin": "House", "keys": [own]}))["updated"], 1);

    // another project, on the same Mac: the same bin, with the same metadata
    let b = empty("shared-keys-b");
    let clip = film(&b);
    let there = b.ok("shared_bin", json!({"op": "list", "bin": "House"}))["items"].clone();
    assert_eq!(there, here);
    let items = there.as_array().unwrap();
    assert_eq!(items.iter().map(|i| (i["name"].as_str().unwrap(), i["kind"].as_str().unwrap_or("media"), i["there"] != json!(false))).collect::<Vec<_>>()[0..2], [("logo.png", "media", true), ("Warm look", "lut", true)], "{there}");
    assert_eq!((items[1]["about"]["mix"].as_f64().map(|m| (m * 10.0).round()), items[3]["preset"]["values"]["radius"].as_f64()), (Some(8.0), Some(7.0)), "{there}");
    // the preset was removed from the library meanwhile: it comes back as it was
    b.ok("library", json!({"op": "remove", "keys": [own]}));
    let o = b.ok("shared_bin", json!({"op": "use", "bin": "House"}));
    assert_eq!(o["added"].as_array().unwrap().len(), 1, "{o}");
    let p = b.app.project();
    let got = p.media.values().find(|x| x.name.starts_with("logo")).unwrap().clone();
    let was = a.app.project().media.values().find(|x| x.name.starts_with("logo")).unwrap().clone();
    assert_eq!(MediaItem { id: 0, bin: 0, order: 0.0, ..(*got).clone() }, MediaItem { id: 0, bin: 0, order: 0.0, ..(*was).clone() });
    let keys: Vec<String> = o["keys"].as_array().unwrap().iter().map(|k| k.as_str().unwrap().to_string()).collect();
    assert_eq!(keys.len(), 4, "{keys:?}");
    // the LUT is a file of the library, listed, with its name, and gives the picture that it gave
    let l = keys[0].strip_prefix("lut:").unwrap();
    assert!(l != lut && std::path::Path::new(l).exists() && std::fs::read(l).unwrap() == std::fs::read(&lut).unwrap());
    assert!(b.ok("lut", json!({"op": "list", "text": "Warm"})).to_string().contains(&*file(l)));
    assert_eq!(pn_engine::library::shelf().name(&keys[0]), Some("Warm look"));
    b.ok("lut", json!({"op": "apply", "clips": [clip], "lut": l}));
    assert_eq!(pixel(&b), want);
    let o = b.ok("fx", json!({"op": "add", "target": clip, "type": keys[2]}));
    let f = b.app.project().active().unwrap().video[0].clips[0].fx.last().unwrap().clone();
    assert!(f.kind == "gaussian_blur" && f.params.float(schemas::video_fx("gaussian_blur").unwrap(), "radius", pn_base::Time::ZERO) == 7.0, "{o}");
    assert_eq!((keys[1].as_str(), keys[3].as_str()), ("lut:builtin:teal_orange", "title:lower_third"));
    // used again, nothing is there twice
    let again = b.ok("shared_bin", json!({"op": "use", "bin": "House"}));
    assert_eq!(again["keys"], json!(keys));
    assert_eq!(again["added"], json!([]));
    // a LUT alone is no step of the project
    let before = b.app.engine.doc.position();
    assert_eq!(b.ok("shared_bin", json!({"op": "use", "bin": "House", "items": ["Warm look"]}))["keys"], json!([keys[0]]));
    assert_eq!(b.app.engine.doc.position(), before);
    // taken out, and what is gone is refused with the file that is missing
    b.ok("shared_bin", json!({"op": "remove", "bin": "House", "items": ["5"]}));
    assert_eq!(a.ok("shared_bin", json!({"op": "list", "bin": "House"}))["items"].as_array().unwrap().len(), 4);
    std::fs::remove_file(&lut).unwrap();
    assert_eq!(a.ok("shared_bin", json!({"op": "list", "bin": "House"}))["items"][1]["there"], false);
    let e = a.no("shared_bin", json!({"op": "use", "bin": "House"}));
    assert!(e.contains("missing") && e.contains("Warm.cube"), "{e}");
    for (k, says) in [("lut:/nowhere/x.cube", "no LUT of the library"), ("lut:builtin:nothing", "no built-in look"), ("own:999", "999"), ("title:nothing", "no preset")] {
        let e = a.no("shared_bin", json!({"op": "add", "bin": "House", "keys": [k]}));
        assert!(e.contains(says), "{k}: {e}");
    }
}
fn file(p: &str) -> String {
    std::path::Path::new(p).file_name().unwrap().to_string_lossy().into_owned()
}
