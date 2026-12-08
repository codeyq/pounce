//! b-parts7, fmt-prores-raw ("playback 4K realtime"): a recording of a sensor of 4112 by 2176 (Sony FS7 by an Atomos recorder; samples.ffmpeg.org, ticket 7887), developed on the GPU
//! and shown in a timeline of 4K with a grade, at its speed. The recording is looked for in `PN_REAL`, else in target/scratch/real/files of this tree.
use pn_base::*;
use pn_engine::Engine;
use pn_engine::cache::{Mode, Settings};
use pn_engine::playback::*;
use pn_model::*;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

#[test]
#[ignore = "measures time: the recording, and a Mac that has something left"]
fn prores_raw_of_4k_plays_at_its_speed() {
    let folder = std::env::var_os("PN_REAL").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/real/files"));
    let f = folder.join("ffmpeg-bugs_trac_ticket7887_Filmplusgear-ProRes-RAW-testfiles-6.mov");
    let Ok(f) = f.canonicalize() else { return pn_base::skips::missing("a ProRes RAW recording (samples.ffmpeg.org, ticket 7887)") };
    let mut best = u64::MAX;
    // (a project of its own each time: nothing is kept from the time before)
    for turn in 0..3 {
        let mut p = Project { uuid: new_uuid(), ..Default::default() };
        let mut m = pn_engine::import::item(&f).unwrap();
        let v = m.info.video[0].clone();
        assert!(v.raw && v.width >= 3840, "{v:?}");
        m.id = p.new_id();
        let (id, rate) = (m.id, v.rate);
        p.media.insert(m.id, Arc::new(m));
        // of what was fetched the first 40 pictures are there: five times one behind the other, each time with another grade of two nodes
        let mut clips = vec![];
        for k in 0..5 {
            let (mut g, mut last) = (Grade::default(), 0);
            for j in 0..2 {
                let mut n = Node { id: p.new_id(), inputs: vec![last], ..Default::default() };
                n.params.set_f(schemas::node(), "exposure", 0.2 - 0.3 * j as f32 + 0.07 * k as f32 + 0.01 * turn as f32).unwrap();
                n.params.set_f(schemas::node(), "contrast", 1.1).unwrap();
                last = n.id;
                g.nodes.push(n)
            }
            g.output = last;
            clips.push(Arc::new(Clip { id: p.new_id(), kind: ClipKind::Media, media: id, start: rate.from_frame(40 * k), dur: rate.from_frame(40), grade: Some(Arc::new(g)), ..Default::default() }))
        }
        let t = Track { id: p.new_id(), clips, ..Default::default() };
        p.active_sequence = p.add_sequence(Sequence { rate, width: 3840, height: 2160, video: vec![Arc::new(t)], ..Default::default() });
        let e = Engine::with(Document::new(p));
        e.sound.set_silent();
        e.background.pretend(Some((0, false, false)));
        e.cache.pretend(|s| *s = Settings { mode: Mode::Off, ..Default::default() });
        let pb = e.playback.clone();
        pb.set_view(ViewSettings { w: 3840, h: 2160, ..ViewSettings::default() });
        pb.seek(Time::ZERO, false);
        std::thread::sleep(Duration::from_millis(1500));
        pb.reset_stats();
        let (t, mut last, mut n, mut gap, mut at) = (Instant::now(), -1, 0, 0f64, Instant::now());
        pb.play(1.0);
        while t.elapsed().as_secs_f64() < 7.0 {
            if let Some(f) = pb.current().filter(|f| f.frame != last) {
                last = f.frame;
                n += 1;
                if n > 5 {
                    gap = gap.max(at.elapsed().as_secs_f64() * 1e3)
                }
                at = Instant::now()
            }
            std::thread::sleep(Duration::from_micros(800))
        }
        let s = pb.stats();
        pb.pause();
        println!("turn {turn}: {n} pictures in 7 s at {rate}, {} drawn, {} dropped, the longest stand {gap:.0} ms, {:.1} ms of GPU each", s.rendered, s.dropped, s.gpu_ms);
        best = best.min(s.dropped as u64);
        e.shutdown(false)
    }
    assert_eq!(best, 0, "pictures were dropped in every turn")
}
