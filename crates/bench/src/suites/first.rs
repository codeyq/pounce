//! The first dissolve, wipe and title of a process: shaders that are made then, and the decoder of the clip that comes in. The product compiles
//! ahead (`pn_render::warm`) and has `pn_media::warm_up` done; these rows do the same and wait for it. Every row is meant for a process of its
//! own (a shader that this process has made already is not made again; the operating system keeps shaders across processes too, which a row
//! cannot undo: a first picture that had to be compiled shows as `compile`, one that was kept does not).
use super::media::{clip, fresh_cache};
use super::play::{self, Eye, Load};
use crate::harness::*;
use crate::result::Kind;
use crate::sys;
use pn_base::*;
use pn_engine::Engine;
use std::sync::Arc;
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const ID: &str = "zf-uhd60-hevc10";
/// Where the first transition of `timeline` begins, with its length.
const AT: std::ops::Range<i64> = 165..195;
const SECS: f64 = 5.0;

/// What the product does before its first window, awaited: milliseconds. Only once per process.
pub fn warmed() -> &'static Result<f64> {
    static W: OnceLock<Result<f64>> = OnceLock::new();
    W.get_or_init(|| {
        pn_media::warm_up();
        let t = Instant::now();
        pn_render::warm();
        // it has no handle: its thread is there while it works
        while !sys::has_thread("pounce.warm") {
            ensure!(t.elapsed() < Duration::from_secs(5), "pn_render::warm started nothing");
            std::thread::sleep(Duration::from_micros(200));
        }
        while sys::has_thread("pounce.warm") {
            ensure!(t.elapsed() < Duration::from_secs(60), "pn_render::warm did not end");
            std::thread::sleep(Duration::from_millis(1));
        }
        Ok(t.elapsed().as_secs_f64() * 1e3)
    })
}
/// Compilation since the last reset: how often and milliseconds.
fn compiled() -> (u64, f64) {
    let (mut n, mut ms) = (0, 0.0);
    for name in ["gpu.compile_library", "gpu.pipeline"] {
        let s = perf::stat(name).snapshot();
        (n, ms) = (n + s.count, ms + s.mean as f64 * s.count.min(1024) as f64);
    }
    (n, ms)
}
fn opened() -> (u64, f64) {
    let s = perf::stat("media.open_decoder").snapshot();
    (s.count, s.max as f64)
}
#[derive(Copy, Clone)]
struct What {
    /// `pn_render::warm` and `pn_media::warm_up` before it.
    warm: bool,
    /// Parks in the second clip first, which opens its decoder and leaves it open.
    second_open: bool,
}
fn once(c: &mut Cx, e: &Arc<Engine>, tag: &str, at: std::ops::Range<i64>, what: What, transition: bool) -> Result<()> {
    let pb = &e.playback;
    let q = e.active()?;
    let fps = q.rate.fps();
    pb.set_sequence(q.id);
    pb.set_view(pn_engine::playback::ViewSettings { w: 3840, h: 2160, quality: pn_render::Quality::Normal, ..Default::default() });
    let wait = |f: i64| -> Result<()> {
        let t = Instant::now();
        pb.seek(q.rate.from_frame(f), false);
        while !pb.current().is_some_and(|v| v.complete && v.frame == f && v.seq == q.id) {
            ensure!(t.elapsed() < Duration::from_secs(10), "frame {f} never arrived");
            std::thread::sleep(Duration::from_millis(2));
        }
        Ok(())
    };
    if what.second_open {
        wait(at.end + 35)?;
    }
    wait(0)?;
    // the observer's own shader is no part of what is asked
    if let Some(f) = pb.current() {
        play::when_drawn(&f, |_| ())?.wait()?;
    }
    let seen = if transition { Some(play::readiness(e)?) } else { None };
    let r = play::play_by(e, (3840, 2160), SECS, Eye::Thread, false)?;
    let (n, ms) = compiled();
    let (opens, open) = opened();
    play::timings(c, &format!("{tag}: "));
    c.value(&format!("{tag}.late"), Kind::Count, r.missed as f64);
    // from the first picture of the transition (or title) to the end of it; the numbers of the pictures are frames of the timeline
    let hole = r.holes.iter().filter(|h| at.start - 8 <= h.frame && h.frame < at.end + 8);
    c.value(&format!("{tag}.longest"), Kind::Wall, hole.map(|h| h.ms).fold(0.0, f64::max) * 1e6);
    let left: i64 = r.holes.iter().filter(|h| at.start - 8 <= h.frame && h.frame < at.end + 8).map(|h| (h.next - h.frame - 1).max(0)).sum();
    c.value(&format!("{tag}.left_out"), Kind::Count, left as f64);
    c.value(&format!("{tag}.compile_ms"), Kind::Wall, ms * 1e6);
    c.value(&format!("{tag}.compiled"), Kind::Count, n as f64);
    c.value(&format!("{tag}.decoders"), Kind::Count, opens as f64);
    c.value(&format!("{tag}.decoder_open"), Kind::Wall, open * 1e6);
    if let Some(h) = seen {
        let v = h.join().map_err(|_| anyhow!("the watcher panicked"))?;
        // the clip that comes in is the first that is not the first clip
        c.value(&format!("{tag}.incoming_ahead"), Kind::Info, v.first().copied().unwrap_or(f64::NAN));
    }
    for h in r.holes.iter().filter(|h| h.next > h.frame + 1 || h.ms > 50.0).take(12) {
        c.note(format!(
            "{tag}: {} -> {} ({:.0} ms, queue {} -> {}, rendered {}, observer late {:.0} ms)",
            h.frame, h.next, h.ms, h.ahead.0, h.ahead.1, h.rendered, h.observer
        ))
    }
    c.param(&format!("{tag} fps"), format!("{fps:.2}"));
    Ok(())
}
fn row(s: &mut Suite, id: &'static str, about: &'static str, load: Load, at: std::ops::Range<i64>, what: What, transition: bool) {
    s.add(Weight::System, format!("play.first.{id}"), format!("4K60 HEVC 10-bit, graded: {about}"), move |c| {
        let (spec, path) = clip(ID)?;
        if what.warm {
            match warmed() {
                Ok(ms) => {
                    c.value("warm", Kind::Wall, ms * 1e6);
                    c.note(format!("shaders compiled ahead and awaited: {ms:.0} ms"))
                }
                Err(e) => bail!("{e:#}"),
            }
        } else {
            c.note("nothing is compiled ahead")
        }
        fresh_cache();
        for (k, tag) in ["first", "second"].into_iter().enumerate() {
            let e = play::engine(play::timeline(&spec, &path, SECS + 1.0, &load)?);
            let r = once(c, &e, tag, at.clone(), what, transition);
            play::close(e);
            r?;
            // the first time of a process is what is asked about; the second one in it is what comes after
            if k == 0 {
                std::thread::sleep(Duration::from_secs(1));
            }
        }
        Ok(())
    });
}
pub fn add(s: &mut Suite) {
    let dissolve = || Load { nodes: 2, transitions: true, ..Default::default() };
    let wipe = || Load { nodes: 2, transitions: true, kind: Some("wipe"), ..Default::default() };
    let title = || Load { nodes: 2, title: true, title_at: AT.start as f64 / 60.0, ..Default::default() };
    let (warm, plain, parked) =
        (What { warm: true, second_open: false }, What { warm: false, second_open: false }, What { warm: true, second_open: true });
    row(s, "dissolve.warm", "the first dissolve of the process, shaders compiled ahead as in the product, twice", dissolve(), AT, warm, true);
    row(s, "dissolve.cold", "the same with nothing compiled ahead", dissolve(), AT, plain, true);
    row(s, "dissolve.open", "the same with the decoder of the second clip already open", dissolve(), AT, parked, true);
    row(s, "wipe", "the first wipe of the process, shaders compiled ahead as in the product, twice", wipe(), AT, warm, true);
    row(
        s,
        "title",
        "the first title of the process, shaders compiled ahead as in the product, twice",
        title(),
        AT.start..AT.start + 90,
        warm,
        false,
    );
    s.add(
        Weight::System,
        "play.first.compile",
        "pn_render::warm awaited in a fresh process: what the product's start leaves to do in the background",
        |c| {
            match warmed() {
                Ok(ms) => c.value("warm", Kind::Wall, ms * 1e6),
                Err(e) => bail!("{e:#}"),
            }
            // the engine timed it itself; the names of the process hold it until reset_all
            let (n, ms) = compiled();
            c.value("compile_ms", Kind::Wall, ms * 1e6);
            c.value("compiled", Kind::Count, n as f64);
            Ok(())
        },
    );
    s.add(
        Weight::System,
        "play.first.decode",
        "opening the clip and its first frame, twice in a process: what a cut or dissolve into it has to do",
        |c| {
            let (_, path) = clip(ID)?;
            for tag in ["first", "second"] {
                fresh_cache();
                pn_media::release(&path);
                let t = Instant::now();
                let v = pn_media::open_video(&path, 0, pn_media::OpenOptions::default())?;
                c.value(&format!("{tag}.open"), Kind::Wall, t.elapsed().as_nanos() as f64);
                let t = Instant::now();
                v.get(0)?;
                c.value(&format!("{tag}.first_frame"), Kind::Wall, t.elapsed().as_nanos() as f64);
                drop(v);
                std::thread::sleep(Duration::from_millis(300));
            }
            Ok(())
        },
    );
}
