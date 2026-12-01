//! cm-override, cm-data-levels: the small pictures of clips are made as each clip reads its recording, also where two clips of one recording show the same
//! moment of it, and where one of them was drawn just before. The recording is the ramp of the kit (media/kit); without it the test says so.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::thumbs::Prio;
use pn_model::camera_rules::Reading;
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use std::sync::Arc;
use std::time::{Duration, Instant};

const H: u32 = 180;
#[test]
fn thumbnails_are_made_as_the_clip_reads() {
    let f = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../media/kit/Patterns/ramp-25.mov");
    if !f.exists() {
        eprintln!("media/kit is missing: skipped");
        return;
    }
    let mut p = Project { next_id: 100, ..Default::default() };
    (p.color.working, p.color.output, p.color.drt) = ("rec709".into(), "srgb".into(), "none".into());
    let media = p.add_media(pn_engine::import::item(&f).unwrap());
    let one = |id: Id, start: i64, input: Reading| Arc::new(Clip { id, media, start: Time::SECOND * start, dur: Time::SECOND, src_in: Time::SECOND / 2, input, ..Default::default() });
    let (full, log) = (Reading { full: Some(true), ..Default::default() }, Reading { space: "nlog".into(), full: None, ..Default::default() });
    // one after the other, and the first two over each other: the upper one covers the left half
    let mut upper = Clip::clone(&one(14, 4, Reading::default()));
    upper.video.set(schemas::clip_video(), "crop", [0.0, 960.0, 0.0, 0.0], None).unwrap();
    let v1 = Track { id: 5, clips: vec![one(11, 0, Reading::default()), one(12, 1, full.clone()), one(13, 2, log), one(15, 4, full)], ..Default::default() };
    let v2 = Track { id: 6, clips: vec![Arc::new(upper)], ..Default::default() };
    let sid = p.add_sequence(Sequence { width: 1920, height: 1080, rate: FrameRate::new(25, 1), video: vec![Arc::new(v1), Arc::new(v2)], ..Default::default() });
    p.active_sequence = sid;
    let e = Engine::with(Document::new(p));
    let (p, q) = (e.doc.snapshot(), e.doc.snapshot().active().unwrap().clone());
    let thumb = |key: u64, t: Time, only: Option<Id>| {
        let t0 = Instant::now();
        loop {
            if let Some(x) = e.thumbs.timeline(key, &p, &q, t, only, H, Prio::Pointer) {
                return pn_render::output::read_image(&pn_gpu::gpu().background, &x, "srgb").unwrap();
            }
            assert!(t0.elapsed() < Duration::from_secs(60), "no picture");
            std::thread::sleep(Duration::from_millis(3));
        }
    };
    let (mut lines, mut flat) = (vec![], 0);
    for (k, (t, only)) in [(0, Some(11)), (1, Some(12)), (2, Some(13)), (4, None)].into_iter().enumerate() {
        let t = Time::SECOND * t + Time::SECOND / 5;
        let small = thumb(k as u64 + 1, t, only);
        let o = RenderOpts { output: Some("srgb".into()), peak_nits: Some(100.0), quality: Quality::High, only, ..RenderOpts::new(small.w, small.h) };
        let want = e.render_frame(&q, t, &o).unwrap();
        // blocks of 8×8 that are not at the edge of the two halves
        let mean = |i: &pn_media::Image, x: u32, y: u32| (0..64).map(|n| i.px[((y * 8 + n / 8) * i.w + x * 8 + n % 8) as usize][1]).sum::<f32>() / 64.0;
        let mut line = vec![];
        for (x, y) in (0..small.h / 8).flat_map(|y| (0..small.w / 8).map(move |x| (x, y))).filter(|(x, _)| (x * 8).abs_diff(small.w / 2) > 16) {
            let (a, b) = (mean(&small, x, y), mean(&want, x, y).clamp(0.0, 1.0));
            // (edges of the chart lie a little elsewhere in a picture that was made smaller in another way)
            let at = |n: i64, m: i64| want.px[((y as i64 * 8 + m).clamp(0, want.h as i64 - 1) * want.w as i64 + (x as i64 * 8 + n).clamp(0, want.w as i64 - 1)) as usize][1];
            let all: Vec<f32> = (-4..12).flat_map(|m| (-4..12).map(move |n| (n, m))).map(|(n, m)| at(n, m)).collect();
            if all.iter().fold(0.0f32, |s, v| s.max((v - b).abs())) > 0.08 {
                line.push(b);
                continue;
            }
            flat += 1;
            assert!((a - b).abs() < 0.02, "picture {k}, block {x},{y}: {a} instead of {b}");
            line.push(b);
        }
        lines.push(line);
    }
    assert!(flat > 800, "{flat} blocks were compared");
    let apart = |a: usize, b: usize| lines[a].iter().zip(&lines[b]).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
    assert!(apart(0, 1) > 0.03 && apart(0, 2) > 0.1 && apart(0, 3) > 0.03 && apart(1, 3) > 0.03, "the readings differ");
}
