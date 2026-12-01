//! Layers of picture files as commands have them (fmt-exr): the list is that of the file, `part` chooses one, importing with parts brings them all.
#![allow(dead_code)]
mod common;
#[path = "../../media/tests/common/exr.rs"]
mod exr;
use common::*;
use exr::{Part, ch};
use serde_json::json;

#[test]
fn layers_are_listed_and_chosen() {
    let k = empty("b-layers");
    let f = k.dir.join("render.exr");
    let value = |c: &str, _: i32, _: i32| match c { "R" => 0.5, "G" => 0.25, "B" => 0.125, "depth.Z" => 7.0, _ => 1.0 };
    let part = Part { attrs: vec![("timeCode", "timecode", [0x0102_0304u32.to_le_bytes(), [0; 4]].concat()), ("framesPerSecond", "rational", [25i32.to_le_bytes(), 1i32.to_le_bytes()].concat())], ..Part::new(64, 36, 4, vec![ch("R", 1), ch("G", 1), ch("B", 1), ch("depth.Z", 2)], value) };
    std::fs::write(&f, exr::file(&[part], false, &pn_media::zlib)).unwrap();
    let m = k.ok("media_import", json!({"paths": [f]}))["imported"][0]["id"].as_str().unwrap().to_string();
    let g = k.ok("media_get", json!({"ids": [m], "fields": ["layers", "meta"]}));
    let i = &g["items"][0];
    assert_eq!(i["layers"], json!([{"part": 1, "name": "", "channels": ["B", "G", "R"], "compression": "PIZ"}, {"part": 2, "name": "depth", "channels": ["Z"], "compression": "PIZ"}]), "{i}");
    assert_eq!(i["meta"]["timecode"], "01:02:03:04");
    k.ok("media_set", json!({"op": "set", "ids": [m], "values": {"part": 2}}));
    let p = k.app.project();
    let x = p.media.values().next().unwrap();
    assert_eq!((x.decode.part, x.info.meta["layer"].as_str()), (2, "depth"));
    assert!(k.no("media_set", json!({"op": "set", "ids": [m], "values": {"part": 3}})).contains("2 layers, not 3"));
    // every one as an item of its own
    let k = empty("b-layers-parts");
    let f2 = k.dir.join("render.exr");
    std::fs::copy(&f, &f2).unwrap();
    let o = k.ok("media_import", json!({"paths": [f2], "parts": true}));
    assert_eq!(o["imported"].as_array().unwrap().len(), 2, "{o}");
    // no layers: an empty list, and a wrong word is told
    let o = k.no("media_get", json!({"fields": ["layer"]}));
    assert!(o.contains("layers"), "{o}");
}
