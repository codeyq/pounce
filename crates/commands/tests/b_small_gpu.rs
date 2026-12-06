//! A GPU that the system begins anew while photographs, frames and pages are written: they are drawn once more, as a render does. (No GPU is hung: a stand-in says so.)
#![cfg(debug_assertions)]
mod cutting;
mod photos;
use photos::*;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn pictures(dir: &Path) -> Vec<Vec<[f32; 4]>> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir).unwrap().flatten().map(|e| e.path()).collect();
    v.sort();
    v.iter().filter_map(|p| pn_media::load_image(p).ok()).map(|i| i.px).collect()
}
#[test]
fn what_is_written_is_drawn_once_more() {
    let d = desk("bs-gpu");
    let c = d.album(&[USUAL, Taken { at: 500, scene: 1, ..USUAL }]);
    d.f.call("photo", json!({"op": "edit", "ids": [c[0]], "values": {"exposure": 0.5, "vignette": -30}}));
    type Args<'a> = Box<dyn Fn(&Path) -> Value + 'a>;
    let kinds: Vec<(&str, &str, Args)> = vec![
        ("photographs", "photo", Box::new(|to| json!({"op": "export", "album": "A", "folder": to, "format": "png", "space": "srgb", "metadata": "none"}))),
        ("a frame", "frame_save", Box::new(|to| json!({"op": "frame", "timeline": "A", "at": 0.5, "path": to.join("f.png")}))),
        ("a page", "photo", Box::new(|to| json!({"op": "print", "album": "A", "path": to.join("p.pdf"), "columns": 2}))),
    ];
    let mut bad = vec![];
    for (what, tool, args) in &kinds {
        let go = |n: &str| {
            let to = d.dir.join(format!("{}-{n}", what.replace(' ', "-")));
            std::fs::create_dir_all(&to).unwrap();
            let r = pn_gpu::autorelease(|| d.f.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, tool, args(&to)));
            (r.map(|_| ()).map_err(|e| format!("{e:#}")), pictures(&to), std::fs::read_dir(&to).unwrap().count())
        };
        let right = go("right");
        assert!(right.0.is_ok() && right.2 > 0, "{what}: {right:?}", right = (&right.0, right.2));
        for times in [1u32, 2] {
            pn_render::forget_pictures();
            d.f.app.engine.cache.forget_pictures();
            pn_media::cache::clear();
            pn_gpu::lost::pretend(times);
            let now = go(&format!("anew{times}"));
            pn_gpu::lost::pretend(0);
            pn_gpu::lost::ask(&|| false);
            println!("{what}, begun anew {times} times: {:?}, {} files", now.0, now.2);
            if now.0.is_err() || now.2 != right.2 || now.1 != right.1 {
                bad.push(format!("{what}, begun anew {times} times: {:?}, {} of {} files", now.0, now.2, right.2))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
