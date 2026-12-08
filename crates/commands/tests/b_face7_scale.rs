//! b-face7, `core-scale`: what opening costs for timelines that are not looked at. By hand: cargo test -p pn-commands --test b_face7_scale -- --ignored --nocapture
mod common;
use common::*;
use pn_base::*;
use pn_commands::{App, Ctx};
use pn_engine::Engine;
use pn_model::*;
use serde_json::json;
use std::sync::Arc;
use std::time::Instant;

fn film(timelines: usize) -> Project {
    let (mut p, r) = (Project { name: "Large".into(), ..Default::default() }, FrameRate::new(25, 1));
    let ids: Vec<Id> = (0..5_000u64)
        .map(|i| {
            let info = MediaInfo { container: "mov".into(), duration: Time::SECOND * 60, fingerprint: i + 1, video: vec![VideoStream { width: 3840, height: 2160, rate: r, frames: 1500, ..Default::default() }], ..Default::default() };
            p.add_media(MediaItem { name: format!("C{i:04}.MP4"), path: format!("/no/such/disk/C{i:04}.MP4"), info, offline: true, ..Default::default() })
        })
        .collect();
    for t in 0..timelines {
        let mut s = Sequence { name: format!("Reel {t}"), rate: r, width: 1920, height: 1080, ..Default::default() };
        for kind in [TrackKind::Video, TrackKind::Audio] {
            let clips = (0..50).map(|i| Arc::new(Clip { id: p.new_id(), media: ids[(t * 37 + i) % ids.len()], name: format!("C{i:04}"), start: r.from_frame(50 * i as i64), dur: r.from_frame(50), ..Default::default() })).collect();
            let track = Arc::new(Track { id: p.new_id(), kind, clips, ..Default::default() });
            if kind == TrackKind::Video { s.video.push(track) } else { s.audio.push(track) }
        }
        p.add_sequence(s);
    }
    p
}
#[test]
#[ignore = "measures; by hand, the load beside the numbers"]
fn what_opening_costs_for_the_other_timelines() {
    let k = empty("b-face7-scale");
    let files: Vec<_> = [1usize, 100].into_iter().map(|n| (n, k.dir.join(format!("{n}.pounce")))).collect();
    for (n, f) in &files {
        Document::new(film(*n)).save(Some(f)).unwrap();
        println!("{n} timelines: {:.2} MB", std::fs::metadata(f).unwrap().len() as f64 / 1e6);
    }
    let mut took = [vec![], vec![]];
    for _ in 0..9 {
        for (i, (_, f)) in files.iter().enumerate() {
            let a = App::new(Engine::new());
            let t = Instant::now();
            a.call(&Ctx { actor: "person", ..Ctx::none() }, "project", json!({"op": "open", "path": f})).unwrap();
            took[i].push(t.elapsed().as_secs_f64() * 1e3)
        }
    }
    let mid = |v: &mut Vec<f64>| { v.sort_by(f64::total_cmp); v[v.len() / 2] };
    let (one, all) = (mid(&mut took[0]), mid(&mut took[1]));
    println!("opened in {one:.0} ms with one, {all:.0} ms with a hundred: {:.2} ms for each that is not looked at", (all - one) / 99.0);
    // what they take: copies of the same film, each by itself
    for (n, _) in &files {
        let text = serialize::project_bytes(&film(*n), None).unwrap();
        let read = || serialize::project_from_str(&text, None).unwrap();
        let first = read();
        let before = sys::resident_memory();
        let held: Vec<Project> = (0..20).map(|_| read()).collect();
        println!("{n} timelines: {:.2} MB in memory", (sys::resident_memory().saturating_sub(before)) as f64 / 20e6);
        drop((held, first))
    }
}
