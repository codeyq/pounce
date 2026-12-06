//! A multicam clip with the grid of its angles: the programme loses nothing whatever the grid costs, and the grid shows as much as is left.
//! Every angle is a file of its own (a link), so that each is decoded.
use super::media::{clip, fresh_cache};
use super::play;
use crate::fixtures::Spec;
use crate::harness::*;
use crate::result::Kind;
use pn_base::*;
use pn_engine::Engine;
use pn_engine::angles::{AngleFeed, AngleStats, AngleView};
use pn_model::*;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::*};
use std::time::Duration;

/// `n` angles of one fixture, `secs` long, shown by one multicam clip.
pub fn project(spec: &Spec, path: &Path, n: usize, secs: f64) -> Result<(Project, Id)> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/multiview");
    std::fs::create_dir_all(&dir)?;
    let mut p = Project::default();
    let info = pn_media::probe(path)?;
    let frames = info.video.first().context("no video stream")?.frames.max(1);
    let len = spec.rate.from_frame(frames);
    let (mut video, mut audio) = (vec![], vec![]);
    for i in 0..n {
        let to = dir.join(format!("{}-{}", i + 1, path.file_name().unwrap_or_default().to_string_lossy()));
        if !to.exists() && std::fs::hard_link(path, &to).is_err() {
            std::fs::copy(path, &to)?;
        }
        let mut info = info.clone();
        info.color_space = spec.space.into();
        let m = p.add_media(MediaItem { name: format!("angle {}", i + 1), path: to.to_string_lossy().into_owned(), info, ..Default::default() });
        let (mut t, mut at) = (Track { id: p.new_id(), name: format!("{}", i + 1), ..Default::default() }, Time::ZERO);
        while at.secs() < secs {
            t.clips.push(Arc::new(Clip { id: p.new_id(), media: m, start: at, dur: len, ..Default::default() }));
            at += len;
        }
        video.push(Arc::new(t));
        audio.push(Arc::new(Track { id: p.new_id(), kind: TrackKind::Audio, ..Default::default() }));
    }
    let base = Sequence { rate: spec.rate, width: spec.w, height: spec.h, ..Default::default() };
    let mc = p.add_sequence(Sequence { multicam: true, video, audio, ..base.clone() });
    let dur = p.seq(mc).context("sequence")?.duration();
    let mut t = Track { id: p.new_id(), ..Default::default() };
    t.clips.push(Arc::new(Clip { id: p.new_id(), kind: ClipKind::Multicam, sequence: mc, dur, ..Default::default() }));
    let track = t.id;
    p.active_sequence = p.add_sequence(Sequence { video: vec![Arc::new(t)], ..base });
    Ok((p, track))
}
fn case(s: &mut Suite, id: &'static str, about: &'static str, fixture: &'static str, n: usize, grid: bool) {
    s.add(Weight::System, format!("multiview.{id}"), about.to_string(), move |c| {
        let (spec, path) = clip(fixture)?;
        let secs = c.secs(8.0).as_secs_f64();
        let (p, track) = project(&spec, &path, n, secs + 1.0)?;
        let mc = p.sequences.values().find(|q| q.multicam).context("multicam")?.id;
        fresh_cache();
        let e = Engine::with(Document::new(p));
        let feed = AngleFeed::new(e.playback.clone(), e.frames.clone(), e.sound.assets.clone());
        // the window asks for the grid with every refresh
        
        let cols = (n as f64).sqrt().ceil() as u32;
        let view = AngleView { multicam: mc, track, first: 0, count: n, w: 1440 / cols, h: 810 / cols, ungraded: false, proxy: false, beside: None };
        let done = Arc::new(AtomicBool::new(false));
        let watch = {
            let (done, feed, e) = (done.clone(), feed.clone(), e.clone());
            std::thread::spawn(move || {
                let mut v: Vec<AngleStats> = vec![];
                // a live cut to the next angle every second and a half
                let mut cut = 1;
                while !done.load(Relaxed) {
                    if grid {
                        feed.show(view.clone());
                        v.push(feed.stats());
                    }
                    let t = e.playback.position();
                    if e.playback.is_playing() && t.secs() > 1.5 * cut as f64 {
                        let p = e.doc.snapshot();
                        if let Some((q, c)) = p.active().and_then(|q| Some((q, q.video[0].at(t)?.1.id))) {
                            let to = [(q.rate.snap_down(t), (cut % n) as u32)];
                            let _ = e.doc.edit("cut", "", |p| pn_model::edit::switch_angles(p, p.active_sequence, c, &to, pn_model::edit::Switch::Picture, true));
                        }
                        cut += 1;
                    }
                    std::thread::sleep(Duration::from_millis(8));
                }
                v
            })
        };
        let r = play::play(&e, (1920, 1080), secs);
        done.store(true, Relaxed);
        let v = watch.join().unwrap_or_default();
        let r = r?;
        c.value("fps", Kind::Rate, r.distinct as f64 / (r.due.max(1) as f64) * e.active()?.rate.fps());
        c.value("late", Kind::Count, r.missed as f64);
        c.metric("gap", Kind::Wall, &r.gaps);
        if grid {
            // after it found its pace
            let settled: Vec<&AngleStats> = v.iter().skip(v.len() / 2).filter(|x| x.angles > 0).collect();
            ensure!(!settled.is_empty(), "the grid never showed anything");
            c.value("grid_fps", Kind::Rate, settled.iter().map(|x| x.fps as f64).sum::<f64>() / settled.len() as f64);
            let mut steps: Vec<u32> = settled.iter().map(|x| x.step).collect();
            steps.sort();
            c.value("grid_step", Kind::Info, steps[steps.len() / 2] as f64);
        }
        drop(feed);
        e.playback.shutdown();
        e.frames.close_all();
        fresh_cache();
        Ok(())
    });
}
pub fn add(s: &mut Suite) {
    case(s, "9xhd60", "nine 1080p60 angles, a live cut every 1.5 s", "zf-hd60-h264", 9, true);
    s.key();
    case(s, "4xuhd60.hevc10", "four 4K60 HEVC 10-bit angles, a live cut every 1.5 s", "pocket4-uhd60-hevc10", 4, true);
    s.key();
    case(s, "4xuhd60.alone", "the same live cuts without the grid", "pocket4-uhd60-hevc10", 4, false);
    case(s, "9xuhd60.hevc10", "nine 4K60 HEVC 10-bit angles, a live cut every 1.5 s", "pocket4-uhd60-hevc10", 9, true);
    case(s, "4xuhd60.prores", "four 4K60 ProRes 422 HQ angles", "iphone-uhd60-prores422hq", 4, true);
    case(s, "9xuhd60.proxy", "nine 4K60 angles as ProRes Proxy", "prores-uhd60-proxy", 9, true);
}
