//! Every page, for what holds on all of them. The Photo page twice: as it is before there are photos (it has nothing of the film then), and with an album.
#![allow(dead_code)]
use pn_commands::Ctx;
use pn_model::SequenceRef;
use pn_views::{Obj, PAGES, Page, Shell};
use serde_json::{Value, json};

/// Every page, and the Photo page once more with an album.
pub fn stops() -> impl Iterator<Item = (Page, bool)> {
    PAGES.into_iter().map(|p| (p, false)).chain([(Page::Photo, true)])
}
pub fn name(page: Page, album: bool) -> &'static str {
    if album { "photo, an album" } else { page.id() }
}
pub fn film(sh: &Shell) -> SequenceRef {
    sh.s.app.engine.doc.snapshot().sequences.values().find(|q| !q.album).expect("a film").clone()
}
/// The album that is open, else the film.
pub fn here(sh: &Shell) -> SequenceRef {
    sh.s.seq().filter(|q| q.album).cloned().unwrap_or_else(|| film(sh))
}
/// What is worked on, one after the other, by what it is called.
pub fn subjects(sh: &Shell) -> Vec<(&'static str, Option<Obj>)> {
    let q = here(sh);
    let mut v = vec![("nothing", None), ("a clip", Some(Obj::Clip(q.video[0].clips[0].id)))];
    if !q.album {
        v.push(("a title", q.video.last().unwrap().clips.first().map(|c| Obj::Clip(c.id))));
        v.push(("a track", Some(Obj::Track(q.video[0].id))));
        v.push(("a sound track", Some(Obj::Track(q.audio[0].id))));
        v.push(("a marker", q.markers.first().map(|m| Obj::Marker(m.id))))
    }
    v.extend([("the timeline", Some(Obj::Timeline(q.id))), ("the project", Some(Obj::Project)), ("the application", Some(Obj::App))]);
    v
}
/// The album is opened (and made, the first time: four photos, two of them in a group, one with a mask), or the film.
pub fn open(sh: &Shell, home: &pn_base::Home, album: bool) {
    let call = |tool: &str, a: Value| sh.s.app.call(&Ctx::none(), tool, a.clone()).unwrap_or_else(|e| panic!("{tool} {a}: {e:#}")).json;
    let p = sh.s.app.engine.doc.snapshot();
    if !album {
        if p.active().is_some_and(|q| q.album) {
            call("timeline", json!({"op": "activate", "timeline": format!("timeline:{}", film(sh).id)}));
        }
        return;
    }
    let id = p.sequences.values().find(|q| q.album).map(|q| json!(format!("timeline:{}", q.id))).unwrap_or_else(|| {
        let dir = home.path().join("Pictures");
        std::fs::create_dir_all(&dir).unwrap();
        let picture = |i: u32| {
            let (w, h) = if i == 1 { (160, 240) } else { (240, 160) };
            let px = (0..w * h).map(|k| 0.3 + 0.1 * i as f32 + 0.1 * (k % w) as f32 / w as f32).map(|v| [v, v, v * 0.9, 1.0]).collect();
            let f = dir.join(format!("q{i}.png"));
            pn_media::save_image(&f, &pn_media::Image { w, h, px, color_space: "srgb".into() }, pn_media::ImageFormat::Png8, 1.0).unwrap();
            f
        };
        let files: Vec<_> = (0..4).map(picture).collect();
        let ids: Vec<Value> = call("media_import", json!({"paths": files}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
        let o = call("photo", json!({"op": "album", "name": "Qq", "ids": ids}));
        let c: Vec<Value> = o["added"].as_array().unwrap().iter().map(|c| c["clip"].clone()).collect();
        call("photo", json!({"op": "join", "ids": [c[2]], "to": c[0]}));
        call("photo", json!({"op": "mask", "ids": [c[0]], "part": "linear", "points": [[0.5, 0.1], [0.5, 0.5]], "values": {"exposure": -0.6}}));
        o["album"].clone()
    });
    call("timeline", json!({"op": "activate", "timeline": id}));
}
