//! b-replay6, ai-provenance: the file of a photo that is made of others (several in one) names the agent who made it, in whatever film it comes into, and those who made one of the others.
mod common;
use common::*;
use pn_commands::Ctx;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn by(k: &Kit, who: &'static str, tool: &str, a: Value) -> Value {
    k.run_as(&Ctx { actor: who, ..Ctx::none() }, tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}"))
}
fn noise(x: u32, y: u32, s: u32) -> f32 {
    let mut v = x.wrapping_mul(374_761_393) ^ y.wrapping_mul(668_265_263) ^ s.wrapping_mul(2_246_822_519);
    v = (v ^ (v >> 13)).wrapping_mul(1_274_126_177);
    ((v ^ (v >> 16)) & 0xffff) as f32 / 65535.0
}
/// Photos of one view, a little noise on each.
fn burst(k: &Kit) -> Vec<PathBuf> {
    ["east", "north", "west"]
        .into_iter()
        .enumerate()
        .map(|(n, name)| {
            let (f, w, h) = (k.dir.join(format!("{name}.png")), 480u32, 320u32);
            let px = (0..w * h).map(|i| (i % w, i / w)).map(|(x, y)| { let b = noise(x / 16, y / 16, 1) * 0.5 + noise(x / 5, y / 5, 2) * 0.25; let g = (noise(x, y, 7 + n as u32) - 0.5) * 0.06; [0.15 + b + g, 0.1 + 0.8 * b + g, 0.2 + 0.6 * b + g, 1.0] }).collect();
            std::fs::write(&f, pn_media::encode_image(&pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap()).unwrap();
            f
        })
        .collect()
}
/// An album of these files: its photos.
fn album(k: &Kit, files: &[PathBuf]) -> Vec<String> {
    by(k, "person", "project", json!({"op": "new", "name": "P", "discard": true}));
    let ids: Vec<Value> = by(k, "person", "media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    by(k, "person", "photo", json!({"op": "album", "name": "A", "ids": ids}));
    k.p().active().unwrap().video.iter().flat_map(|t| &t.clips).map(|c| format!("clip:{}", c.id)).collect()
}
fn merged(k: &Kit, who: &'static str, clips: &[String], to: &str) -> PathBuf {
    let d = k.dir.join(to);
    std::fs::create_dir_all(&d).unwrap();
    let o = by(k, who, "photo", json!({"op": "merge", "ids": clips, "kind": "noise", "folder": d}));
    let o = match o["job"].as_str() {
        Some(j) => {
            let w = by(k, "person", "job", json!({"op": "wait", "job": j, "timeout": 25}));
            assert_eq!(w["state"], "done", "{w}");
            w
        }
        None => o,
    };
    let _ = o;
    std::fs::read_dir(&d).unwrap().flatten().map(|e| e.path()).find(|f| f.extension().is_some_and(|e| e == "dng" || e == "tif")).expect("a file")
}
/// Who is named on a file that comes into another film.
fn names(k: &Kit, f: &Path) -> Vec<String> {
    by(k, "person", "project", json!({"op": "new", "name": "Other", "discard": true}));
    by(k, "person", "media_import", json!({"paths": [f]}));
    k.p().media.values().next().expect("it came in").by_ai.keys().cloned().collect()
}
#[test]
fn a_photo_that_is_made_of_others() {
    let _home = pn_base::Home::new();
    let k = empty("b-replay6-made");
    let files = burst(&k);
    // an agent made it: it names that one
    let c = album(&k, &files);
    let a = merged(&k, "agent:t", &c, "by-agent");
    assert_eq!(names(&k, &a), ["t"], "an agent's");
    // under another name, elsewhere
    let moved = k.dir.join("elsewhere.dng");
    std::fs::copy(&a, &moved).unwrap();
    assert_eq!(names(&k, &moved), ["t"], "a copy of it");
    // the person made it (of two of them: the same file would be the agent's): it names nobody, whoever edited one of the photos
    let c = album(&k, &files[..2]);
    by(&k, "agent:u", "photo", json!({"op": "edit", "ids": [c[0]], "values": {"exposure": 0.7}}));
    let p = merged(&k, "person", &c, "by-person");
    assert_eq!(names(&k, &p), Vec::<String>::new(), "the person's");
    // the person made it of one that an agent made
    let c = album(&k, &[a, files[1].clone(), files[2].clone()]);
    let p = merged(&k, "person", &c, "of-the-agents");
    assert_eq!(names(&k, &p), ["t"], "made of an agent's");
}
