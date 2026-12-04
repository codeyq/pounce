//! Measurements of b-mend20  run alone): what the held state of a render asks of every frame that holds no still.
use pn_media::{OpenOptions, Stamp};
use pn_model::Pictures;
use pn_render::held::{self, Held};
use std::sync::Arc;
use std::time::Instant;

/// A frame of two recordings (a dissolve), as `FrameServer::source_as` and `collect_as` ask: nanoseconds a frame, the median of nine rounds of 100,000.
#[test]
#[ignore]
fn what_the_held_state_costs_a_frame() {
    let h = Arc::new(Held::default());
    let _b = h.bind();
    let paths = ["/Volumes/Footage/A001_C002.mov", "/Volumes/Footage/A001_C003.mov"];
    let how = Pictures::Auto;
    for p in paths {
        assert!(h.saw(p, how, Stamp { ino: 7, size: 9, ..Default::default() }));
    }
    let keys: Vec<held::Of> = paths.iter().map(|p| (p.to_string(), 0, OpenOptions::default())).collect();
    let frame = || {
        for (k, p) in keys.iter().zip(paths) {
            let h = held::now().unwrap();
            std::hint::black_box(h.still(k));
            std::hint::black_box(h.was_seen(p, how));
        }
        let h = held::now().filter(|h| h.holds_stills());
        std::hint::black_box(h.is_some());
    };
    let mut v: Vec<f64> = (0..9)
        .map(|_| {
            let t = Instant::now();
            (0..100_000).for_each(|_| frame());
            t.elapsed().as_secs_f64() * 1e9 / 100_000.0
        })
        .collect();
    v.sort_by(f64::total_cmp);
    println!("B20 held state: {:.0} ns a frame (of {:.0} to {:.0})", v[4], v[0], v[8]);
}
