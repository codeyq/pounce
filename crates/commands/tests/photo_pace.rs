//! What a person waits for and what nobody waits for: a person's Auto goes on at once on a warm Mac, and waits while something is played, so that the
//! player drops nothing; work behind what is shown goes at the pace of background work.
mod cutting;
mod photos;
use photos::*;
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// One test: the pace is one for the process.
#[test]
fn a_person_waits_for_nothing_but_what_is_played() {
    let d = desk("pace");
    let c = d.album(&[USUAL, Taken { scene: 1, at: 40, ..USUAL }, Taken { scene: 2, at: 90, ..USUAL }, Taken { scene: 1, at: 200, ..USUAL }]);
    let app = d.f.app.clone();
    let person = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
    let agent = pn_commands::Ctx { actor: "agent:test", ..pn_commands::Ctx::none() };
    let tone = |ctx: &pn_commands::Ctx, values: f64| {
        // (another value each time, so that nothing is taken from before)
        app.call(ctx, "photo", json!({"op": "edit", "ids": c, "values": {"exposure": values}})).unwrap();
        let t = Instant::now();
        app.call(ctx, "photo", json!({"op": "tone", "ids": c})).unwrap();
        t.elapsed()
    };
    tone(&person, 0.1);
    // a warm Mac: an agent's rests, a person's does not (interleaved, the smallest of three)
    app.engine.background.pretend(Some((2, false, false)));
    let (mut p, mut a) = (vec![], vec![]);
    for k in 0..3 {
        p.push(tone(&person, 0.2 + k as f64 * 0.1));
        a.push(tone(&agent, 0.25 + k as f64 * 0.1));
    }
    let (p, a) = (p.into_iter().min().unwrap(), a.into_iter().min().unwrap());
    println!("on a warm Mac: a person's {p:?}, an agent's {a:?}");
    assert!(a.as_secs_f64() > p.as_secs_f64() * 1.3, "a person's {p:?}, an agent's {a:?}");
    // while something is played a person's waits, and goes on when it has stopped
    app.engine.background.pretend(Some((0, false, false)));
    let playing = Arc::new(AtomicBool::new(true));
    let on = playing.clone();
    app.engine.background.sensor(move |s| s.playing |= on.load(Ordering::Relaxed));
    app.engine.background.sense();
    let (app2, c2) = (app.clone(), c.clone());
    let run = std::thread::spawn(move || {
        let person = pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() };
        app2.call(&person, "photo", json!({"op": "edit", "ids": c2, "values": {"exposure": 0.9}})).unwrap();
        app2.call(&person, "photo", json!({"op": "tone", "ids": c2})).map(drop).map_err(|e| format!("{e:#}"))
    });
    std::thread::sleep(Duration::from_millis(1500));
    let waited = !run.is_finished();
    playing.store(false, Ordering::Relaxed);
    app.engine.background.sense();
    let done = run.join().unwrap();
    assert!(waited && done.is_ok(), "it went on while something was played ({waited}), or failed: {done:?}");
}
