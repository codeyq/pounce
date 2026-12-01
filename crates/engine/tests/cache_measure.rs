//! What measuring asks of the GPU. Alone in its process: it counts what the device has given.
use pn_base::*;
use pn_engine::Engine;
use pn_gpu::gpu;
use pn_model::*;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// However many frames are measured, the pictures of two of them are on the GPU at once, and no more.
#[test]
fn measuring_holds_two_frames_at_once() {
    let rate = FrameRate::new(25, 1);
    let mut p = Project::default();
    let id = p.new_id();
    let mut c = Clip { id, kind: ClipKind::Generator, generator: "grid".into(), dur: rate.from_frame(60), ..Default::default() };
    for kind in ["gaussian_blur", "sharpen", "glow"] {
        c.fx.push(Effect::new(p.new_id(), kind));
    }
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { width: 4096, height: 2304, rate, video: vec![Arc::new(t)], ..Default::default() });
    let e = Engine::with(Document::new(p));
    let seq = e.project().active().unwrap().clone();
    // whatever is made once (pipelines, what the pool keeps) is there
    assert!(e.cache.measure_now(&seq, 0..60).is_some());
    let q = &gpu().background;
    // what is on the GPU while it stands still and `n` frames are measured
    let held = |n: i64| -> u64 {
        gpu().trim(0.0);
        std::thread::sleep(Duration::from_millis(100));
        let before = gpu().allocated();
        let hold = q.hold().unwrap();
        let (e2, s2) = (e.clone(), seq.clone());
        let t = std::thread::spawn(move || e2.cache.measure_now(&s2, 0..n).is_some());
        // until nothing more is asked for
        let (mut most, mut since) = (0, Instant::now());
        while since.elapsed() < Duration::from_millis(700) {
            let now = gpu().allocated().saturating_sub(before);
            if now > most {
                (most, since) = (now, Instant::now());
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        drop(hold);
        assert!(t.join().unwrap());
        most
    };
    let one = held(1);
    let all = held(60);
    println!("one frame {} MB, eight of sixty {} MB", one >> 20, all >> 20);
    assert!(one > 4096 * 2304 * 8, "a frame has pictures in between: {one}");
    assert!(all as f64 <= one as f64 * 2.3, "{all} for {one} a frame");
    e.shutdown(false);
}
