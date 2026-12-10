//! Photos in films: camera RAW begins there as its camera showed it, and photos are shots of a montage, which fill the frame and move.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_base::{Id, Time};
use pn_commands::Ctx;
use pn_model::*;
use serde_json::{Value, json};
use std::time::{Duration, Instant};

fn raw(d: &Desk, n: u32) -> Vec<String> {
    let paths: Vec<_> = (0..n)
        .map(|k| {
            let p = d.dir.join(format!("DSC_{k:04}.DNG"));
            let t = Taken { scene: k, moved: k as f32 * 0.1, ..USUAL };
            dng::write(&p, 600, 400, "2026:05:04 10:00:00", |x, y| light(&t, x as f32 / 600.0, y as f32 / 400.0).map(|v| v as f64));
            p
        })
        .collect();
    let o = d.f.call("media_import", json!({"paths": paths}));
    o["imported"].as_array().unwrap().iter().map(|m| m["id"].as_str().unwrap().to_string()).collect()
}
fn film(d: &Desk) {
    d.f.call("timeline", json!({"op": "create", "name": "Film", "rate": "25", "size": [640, 360]}));
}
fn clips(d: &Desk) -> Vec<ClipRef> {
    d.f.app.engine.doc.snapshot().active().unwrap().video.iter().flat_map(|t| t.clips.clone()).collect()
}
fn began(c: &Clip) -> bool {
    c.grade.iter().flat_map(|g| &g.nodes).any(|n| n.label == pn_engine::photos::CAMERA)
}
fn until(what: &str, f: impl Fn() -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !f() {
        assert!(Instant::now() < end, "{what}");
        std::thread::sleep(Duration::from_millis(10))
    }
}
fn zoomed(c: &Clip) -> [f32; 2] {
    let t = |x: Time| c.video.get(schemas::clip_video(), schemas::cv::ZOOM, c.key_origin + x)[0];
    [t(Time::ZERO), t(c.dur)]
}

/// Camera RAW that is put into a film is dark and flat for a moment: then it is as its camera showed it, in the same step; how it lies in the film stays, and what somebody did to
/// it meanwhile too.
#[test]
fn raw_begins_in_a_film_as_in_an_album() {
    let d = desk("film-raw");
    let ids = raw(&d, 2);
    film(&d);
    let steps = |d: &Desk| d.f.app.engine.doc.history().len();
    let was = steps(&d);
    d.f.call("place", json!({"source": {"media": ids[0], "duration": 2}, "mode": "append"}));
    let c = clips(&d)[0].id;
    d.f.call("param_set", json!({"target": format!("clip:{c}"), "values": {"zoom": 1.3}}));
    until("it begins", || began(&clips(&d)[0]));
    assert!((zoomed(&clips(&d)[0])[0] - 1.3).abs() < 1e-3, "how it lies in the film is the film's");
    // one step of its own, as something else was done meanwhile; alone it is none
    d.f.call("place", json!({"source": {"media": ids[1], "duration": 2}, "mode": "append"}));
    until("the other one too", || clips(&d).iter().all(|c| began(c)));
    until("its step is that of the placing", || steps(&d) <= was + 4);
    d.f.call("history", json!({"op": "undo"}));
    assert_eq!(clips(&d).len(), 1, "what brought it takes it back");
    d.f.call("history", json!({"op": "redo"}));
    assert!(clips(&d).len() == 2 && clips(&d).iter().all(|c| began(c)));
    // no album is made for it, and a second clip of it has it at once
    assert!(!d.f.app.engine.doc.snapshot().sequences.values().any(|q| q.album));
    d.f.call("place", json!({"source": {"media": ids[0], "duration": 2}, "mode": "append"}));
    assert!(began(&clips(&d)[2]));
}
/// An agent that looks at what it has placed sees it as it begins.
#[test]
fn an_agent_sees_it_as_it_begins() {
    let d = desk("film-agent");
    let ids = raw(&d, 1);
    film(&d);
    let agent = |tool: &str, v: Value| d.f.app.call(&Ctx { actor: "agent:test", ..Ctx::none() }, tool, v).unwrap();
    agent("place", json!({"source": {"media": ids[0], "duration": 2}, "mode": "append"}));
    agent("frame_get", json!({"op": "frame", "at": "5f", "width": 320}));
    assert!(began(&clips(&d)[0]));
    // graded before it could begin: it is the agent's
    agent("grade", json!({"op": "reset", "clips": ["all"]}));
}
/// Photos are shots of a montage: developed, they fill the frame and move over it from their first frame to their last; all of it is one step.
#[test]
fn photos_are_shots_of_a_montage() {
    let d = desk("film-montage");
    let mut ids = raw(&d, 2);
    ids.extend((0..3).map(|k| d.photo(&format!("IMG_{k}.jpg"), Taken { scene: 3 + k, moved: 0.3 * k as f32, ..USUAL })));
    let before = d.state();
    let a = json!({"op": "montage", "ids": ids, "secs": 8, "flawed": true, "repeat": true, "music": "none", "size": [640, 360], "rate": "25"});
    let dry = d.f.call("assemble", { let mut a = a.clone(); a["dry_run"] = json!(true); a["images"] = json!(false); a });
    assert!(dry["cuts"].as_array().is_some_and(|c| c.len() >= 2), "{dry}");
    assert_eq!(d.state(), before, "looking changes nothing");
    let o = d.f.call("assemble", { let mut a = a.clone(); a["title"] = json!("Autumn"); a["dissolve"] = json!(0.4); a });
    let all: Vec<ClipRef> = clips(&d).into_iter().filter(|c| c.kind == ClipKind::Media).collect();
    assert!(all.len() >= 2, "{o}");
    // one goes over into the next, and its name stands over its beginning
    assert!(all[1..].iter().all(|c| c.head.as_ref().is_some_and(|t| t.kind == "cross_dissolve" && t.dur.secs() <= 0.41)), "{o}");
    assert!(clips(&d).iter().any(|c| c.kind == ClipKind::Title && c.gen_params.text("text") == "Autumn" && c.start.secs() < 1.0), "{o}");
    let p = d.f.app.engine.doc.snapshot();
    for c in &all {
        let z = zoomed(c);
        assert!(c.video.animated("zoom") && z[0] != z[1] && z.iter().all(|z| (1.0..1.2).contains(z)), "{} {z:?}", c.name);
        assert_eq!(c.video.get(schemas::clip_video(), schemas::cv::FIT, Time::ZERO)[0], 1.0, "it fills the frame");
        assert_eq!(began(c), p.media[&c.media].is_raw_photo(), "{}", c.name);
    }
    let seen: std::collections::HashSet<Id> = all.iter().map(|c| c.media).collect();
    assert_eq!(seen.len(), all.len(), "each once");
    assert!(!p.sequences.values().any(|q| q.album), "no album is left of it");
    d.f.call("history", json!({"op": "undo"}));
    assert_eq!(d.state(), before, "one step");
}
/// Which photos a montage takes by itself: none where there is something that moves, unless they are asked for; those of an album where one is named.
#[test]
fn photos_come_when_they_are_wanted() {
    let d = desk("film-which");
    let ids: Vec<String> = (0..3).map(|k| d.photo(&format!("IMG_{k}.jpg"), Taken { scene: 3 + k, moved: 0.3 * k as f32, ..USUAL })).collect();
    let plan = |more: Value| {
        let mut a = json!({"op": "montage", "secs": 6, "flawed": true, "repeat": true, "music": "none", "dry_run": true, "images": false, "shortest": 0.5});
        more.as_object().unwrap().iter().for_each(|(k, v)| a[k] = v.clone());
        d.f.app.call(&Ctx::none(), "assemble", a).map(|o| o.json).map_err(|e| format!("{e:#}"))
    };
    let of = |o: &Value| o["cuts"].as_array().unwrap().iter().filter(|c| ids.iter().any(|i| c.as_str().unwrap().contains(&format!("{i} ")))).count();
    assert!(of(&plan(json!({"photos": true})).unwrap()) >= 2);
    d.f.call("photo", json!({"op": "album", "name": "Two", "ids": &ids[..2]}));
    let o = plan(json!({"album": "Two"})).unwrap();
    assert!(of(&o) == o["cuts"].as_array().unwrap().len() && of(&o) >= 1 && !o["cuts"].to_string().contains(&format!("{} ", ids[2])), "{o}");
    // (rejected ones are none)
    d.f.call("photo", json!({"op": "tag", "ids": ids, "rating": -1}));
    let o = plan(json!({"photos": true}));
    assert!(o.as_ref().map_or(true, |o| of(o) == 0), "{o:?}");
}
/// Photos alone are shown in the order in which they were taken, each of them.
#[test]
fn photos_alone_come_as_they_were_taken() {
    let d = desk("film-order");
    let ids: Vec<String> = (0..4).map(|k| d.photo(&format!("IMG_{k}.jpg"), Taken { at: [90, 30, 60, 0][k as usize], scene: 3 + k, moved: 0.3 * k as f32, ..USUAL })).collect();
    let o = d.f.call("assemble", json!({"op": "montage", "ids": ids, "flawed": true, "repeat": true, "music": "none", "dry_run": true, "images": false}));
    let at: Vec<usize> = o["cuts"].as_array().unwrap().iter().filter_map(|c| ids.iter().position(|i| c.as_str().unwrap().contains(&format!("{i} ")))).collect();
    assert_eq!(at, [3, 1, 2, 0], "{o}");
    assert!((8.0..16.0).contains(&o["secs"].as_f64().unwrap()), "{o}");
}
