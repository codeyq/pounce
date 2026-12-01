//! An engine that is let go of takes its players along, with the pictures that they keep ready: also those that rest, which nothing wakes for a minute.
use pn_base::*;
use pn_engine::Engine;
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
fn a_player_that_rests_goes_with_its_engine() {
    let mut p = Project::default();
    let c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: Time::SECOND * 10, ..Default::default() };
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let id = p.add_sequence(Sequence { rate: FrameRate::new(25, 1), width: 64, height: 36, video: vec![Arc::new(t)], ..Default::default() });
    p.active_sequence = id;
    let e = Engine::with(Document::new(p));
    for player in [&e.playback, &e.source] {
        player.set_sequence(id);
        player.seek(Time::SECOND, false);
        let end = Instant::now() + Duration::from_secs(30);
        while !player.settled() {
            assert!(Instant::now() < end, "it does not come to rest");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    // (what is kept ready for it is made after a moment)
    std::thread::sleep(Duration::from_millis(400));
    let (players, frames, doc, cache) = ([&e.playback, &e.source].map(Arc::downgrade), Arc::downgrade(&e.frames), Arc::downgrade(&e.doc), Arc::downgrade(&e.cache));
    drop(e);
    let t0 = Instant::now();
    let left = || [players[0].strong_count(), players[1].strong_count(), frames.strong_count(), doc.strong_count(), cache.strong_count()];
    while left() != [0; 5] {
        assert!(t0.elapsed() < Duration::from_secs(10), "players, frames, document, cache that are still held: {:?}", left());
        std::thread::sleep(Duration::from_millis(5));
    }
}
