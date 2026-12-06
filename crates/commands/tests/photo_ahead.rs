//! Photos of an album, one after the other: the next one is developed before somebody goes to it.
mod cutting;
#[path = "../../media/tests/common/dng.rs"]
mod dng;
mod photos;
use photos::*;
use pn_engine::playback::{ViewSettings, ViewerFrame};
use pn_model::*;
use pn_render::{Plan, RenderOpts};
use serde_json::json;
use std::sync::Arc;
use std::time::{Duration, Instant};

const VIEW: (u32, u32) = (600, 400);
fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let t = Instant::now();
    while !ok() {
        assert!(t.elapsed() < Duration::from_secs(30), "{what}");
        std::thread::sleep(Duration::from_millis(2))
    }
}
#[test]
fn the_next_photo_is_there_before_somebody_goes_to_it() {
    let d = desk("ahead");
    let paths: Vec<_> = (0..6u32).map(|k| {
        let p = d.dir.join(format!("DSC_{k}.DNG"));
        dng::write(&p, 900, 600, "2026:09:03 06:45:12", |x, y| dng::chart(x + k * 40, y, 900, 600));
        p
    }).collect();
    let ids: Vec<_> = d.f.call("media_import", json!({"paths": paths}))["imported"].as_array().unwrap().iter().map(|m| m["id"].clone()).collect();
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": ids, "plain": true}));
    let id = o["album"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap();
    let (p, e) = (d.f.app.project(), &d.f.app.engine);
    let seq = p.seq(id).unwrap().clone();
    let clips: Vec<ClipRef> = seq.video.iter().flat_map(|t| t.clips.iter().cloned()).collect();
    let there = |k: usize| pn_engine::photos::missing(&e.frames, &Plan::build(&p, &seq, clips[k].start, &RenderOpts::new(VIEW.0, VIEW.1))).is_empty();
    let pb = &e.playback;
    pb.set_sequence(id);
    pb.set_view(ViewSettings { w: VIEW.0, h: VIEW.1, ..Default::default() });
    let go = |k: usize| -> Arc<ViewerFrame> {
        pb.seek(clips[k].start, false);
        let (f, rev) = (seq.rate.to_frame(clips[k].start), e.doc.revision());
        until(&format!("photo {k} never came"), || pb.current().is_some_and(|v| v.frame == f && v.rev >= rev && v.complete && v.faults.is_empty()));
        pb.current().unwrap()
    };
    go(1);
    until("those beside it are not developed", || there(2) && there(0) && there(3));
    assert!(!there(4) && !there(5), "more than those beside it are developed");
    // back, so that the direction is another one
    go(3);
    until("on from there", || there(4) && there(5));
    go(0);
    // a photo whose light is changed is another one: it is developed anew, and then those beside it are there as before
    d.f.call("photo", json!({"op": "edit", "ids": [o["added"][0]["clip"]], "values": {"white_balance": "tungsten"}}));
    go(0);
    // nobody looks any more
    pb.shutdown();
    pn_media::cache::clear();
    std::thread::sleep(Duration::from_millis(300));
    assert!((0..6).all(|k| !there(k)), "photos are developed for a player that is over")
}
/// A photo that was made brighter is in the strip what it is in the viewer: its sky has drawing in both (not what is left of it in the picture of its camera).
#[test]
fn the_strip_shows_what_the_viewer_shows() {
    let d = desk("strip");
    let p = d.dir.join("DSC_1.DNG");
    // from black to what saturates the sensor, bluish above
    dng::write(&p, 900, 600, "2026:09:03 06:45:12", |x, y| { let v = (x as f64 / 900.0).powi(2); [v * 0.8, v * 0.9, v * (0.9 + 0.1 * y as f64 / 600.0)] });
    let id = d.f.call("media_import", json!({"paths": [p]}))["imported"][0]["id"].clone();
    let o = d.f.call("photo", json!({"op": "album", "name": "A", "ids": [id]}));
    d.f.call("photo", json!({"op": "auto", "album": "A"}));
    d.f.call("photo", json!({"op": "edit", "ids": [o["added"][0]["clip"]], "values": {"exposure": 0.8, "highlights": -60}}));
    let (p, e) = (d.f.app.project(), &d.f.app.engine);
    let seq = p.seq(o["album"].as_str().unwrap().strip_prefix("timeline:").unwrap().parse().unwrap()).unwrap().clone();
    let c = seq.video.iter().flat_map(|t| &t.clips).next().unwrap().clone();
    let t = seq.rate.snap_down(c.start + c.dur / 2);
    let mut small = None;
    until("no picture of the strip", || {
        small = e.thumbs.timeline(1, &p, &seq, t, Some(c.id), 216, pn_engine::thumbs::Prio::Visible);
        small.is_some()
    });
    let small = pn_render::read_image(&pn_gpu::gpu().background, &small.unwrap(), "srgb").unwrap();
    let o = RenderOpts { output: Some("srgb".into()), peak_nits: Some(100.0), only: Some(c.id), ..RenderOpts::new(small.w, small.h) };
    let large = e.picture_in(&Plan::build(&p, &seq, t, &o), pn_gpu::fmt::RGBA16F).unwrap().image;
    let off: Vec<f32> = small.px.iter().zip(&large.px).map(|(a, b)| (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)).collect();
    let (mean, most) = (off.iter().sum::<f32>() / off.len() as f32, off.iter().cloned().fold(0.0, f32::max));
    println!("the strip is off by {mean} in the mean, {most} at the most");
    assert!(mean < 0.015, "{mean}, {most}");
}
