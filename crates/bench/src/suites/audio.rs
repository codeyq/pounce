//! Audio engine: cost of the mixer, worst callback, effects, time-stretch, offline speed.
use crate::harness::*;
use crate::result::Kind;
use crate::stats::Rng;
use crate::sys;
use pn_audio::{Assets, DeviceChoice, MemAsset, Mixer, Player, PlayerConfig, RenderOpts};
use pn_base::*;
use pn_media::AudioAsset;
use pn_model::*;
use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const BLOCK: usize = 512;
const SECS: f64 = 30.0;
struct Map(HashMap<Id, Arc<dyn AudioAsset>>);
impl Assets for Map {
    fn get(&self, m: &MediaItem, _: u32, _: u32) -> Option<Arc<dyn AudioAsset>> {
        self.0.get(&m.id).cloned()
    }
}
/// What every track carries.
#[derive(Clone, Copy, Default)]
struct Strip {
    eq: bool,
    comp: bool,
    /// Two clips crossfading for the whole length.
    crossfade: bool,
    fx: Option<&'static str>,
    speed: f64,
}
struct Session {
    p: ProjectRef,
    s: SequenceRef,
    a: Map,
}
/// `tracks` stereo tracks of filtered noise.
fn session(tracks: usize, k: Strip) -> Result<Session> {
    let mut p = Project { next_id: 1000, ..Default::default() };
    let mut assets = HashMap::new();
    let mut r = Rng::new(1);
    let mut ids = vec![];
    for _ in 0..8 {
        let id = p.new_id();
        let mut lp = 0.0f32;
        let d: Vec<f32> = (0..(RATE as f64 * SECS) as usize * 2)
            .map(|_| {
                lp += ((r.f64() as f32 - 0.5) * 0.6 - lp) * 0.2;
                lp
            })
            .collect();
        p.add_media(MediaItem { id, path: format!("/m/{id}"), ..Default::default() });
        assets.insert(id, Arc::new(MemAsset::new(RATE, 2, d)) as Arc<dyn AudioAsset>);
        ids.push(id);
    }
    let sch = schemas::track_audio();
    let mut s = Sequence { id: 1, ..Default::default() };
    for t in 0..tracks as u64 {
        let mut tr = Track { id: 10 + t, kind: TrackKind::Audio, ..Default::default() };
        let n = if k.crossfade { 2 } else { 1 };
        for c in 0..n {
            let id = p.new_id();
            let len = Time::from_secs(SECS / n as f64);
            let mut clip = Clip {
                id,
                media: ids[((t + c) % 8) as usize],
                start: len * c as i64,
                dur: len,
                src_in: len * c as i64,
                speed: if k.speed > 0.0 { k.speed } else { 1.0 },
                ..Default::default()
            };
            if c == 1 {
                clip.head =
                    Some(Transition { kind: "audio_fade".into(), dur: Time::from_secs(SECS - 1.0), align: 0.5, ..Default::default() });
            }
            tr.clips.push(Arc::new(clip));
        }
        let mut set = |id: &str, v: f32| tr.audio.set_f(sch, id, v);
        if k.eq {
            for (id, v) in [("eq_on", 1.0), ("eq2_gain", 3.0), ("eq3_gain", -4.0), ("eq4_gain", 2.5), ("eq5_gain", 5.0)] {
                set(id, v)?
            }
        }
        if k.comp {
            for (id, v) in [("comp_on", 1.0), ("comp_threshold", -24.0), ("comp_ratio", 4.0)] {
                set(id, v)?
            }
        }
        set("volume", -10.0)?;
        if let Some(f) = k.fx {
            tr.afx.push(Effect::new(p.new_id(), f));
        }
        s.audio.push(Arc::new(tr));
    }
    s.master.set_f(sch, "lim_on", 1.0)?;
    p.add_sequence(s);
    let p = Arc::new(p);
    let s = p.seq(1).context("sequence")?.clone();
    Ok(Session { p, s, a: Map(assets) })
}
/// Blocks of 512 frames, one after the other: nanoseconds per block, and heap allocations made inside `render` (there must be none).
fn blocks(m: &mut Mixer, s: &Session, n: usize, mut each: impl FnMut(usize)) -> (Vec<f64>, u64) {
    let o = RenderOpts::default();
    let mut out = vec![0.0f32; BLOCK * 2];
    m.set_project(&s.p, &s.s, &o);
    for k in 0..40 {
        m.render(&s.p, &s.s, (k * BLOCK) as i64, &mut out, &s.a, &o);
    }
    let mut allocs = 0;
    let v = (40..40 + n)
        .map(|k| {
            m.prefetch(&s.p, 8192, &s.a, &o);
            each(k - 40);
            let (a, t) = (crate::alloc::thread(), Instant::now());
            m.render(&s.p, &s.s, (k * BLOCK) as i64, &mut out, &s.a, &o);
            let el = t.elapsed().as_nanos() as f64;
            allocs += (crate::alloc::thread() - a).calls;
            el
        })
        .collect();
    (v, allocs)
}
fn mix_case(c: &mut Cx, s: &Session) -> Result<()> {
    sys::use_performance_cores();
    let mut m = Mixer::new(RATE);
    let n = c.scaled(1200).min(2500);
    let c0 = sys::counters();
    let (v, allocs) = blocks(&mut m, s, n, |_| {});
    let d = sys::counters() - c0;
    traced(c.opts.sites, || blocks(&mut m, s, 8, |_| {}));
    let per = (n + 40) as f64;
    let deadline = BLOCK as f64 / RATE as f64 * 1e9;
    c.metric("wall", Kind::Wall, &v);
    c.value("cpu", Kind::Cpu, d.cpu_ns as f64 / per);
    c.value("instr", Kind::Instr, d.instructions as f64 / per);
    c.value("core_pct", Kind::Ratio, 100.0 * d.cpu_ns as f64 / per / deadline);
    c.value("energy", Kind::Energy, d.energy_nj as f64 / per);
    c.value("allocs", Kind::Allocs, allocs as f64 / n as f64);
    Ok(())
}
/// Playing at a speed, at real-time pace: the callback is called as a device would, the mix thread of the player fills in front of it. `turns`: every
/// quarter of a second another one of the speeds is asked for (`set_speed`). No sound device is opened.
fn review(c: &mut Cx, x: Session, speeds: &[f64], turns: bool) -> Result<()> {
    let cfg = PlayerConfig { rate: RATE, device: DeviceChoice::Manual, ..Default::default() };
    let p = Player::new(cfg, Arc::new(x.a))?;
    p.set_project(&x.p, &x.s);
    p.set_loop(Some((Time::from_secs(0.5), Time::from_secs(SECS - 0.5))));
    sys::use_performance_cores();
    p.play(Time::from_secs(SECS / 2.0), speeds[0]);
    let t0 = Instant::now();
    while !p.is_playing() && t0.elapsed().as_secs() < 20 {
        std::thread::sleep(Duration::from_millis(1));
    }
    ensure!(p.is_playing(), "it does not begin");
    let period = Duration::from_nanos((BLOCK as u64 * 1_000_000_000) / RATE as u64);
    let n = ((c.secs(6.0).as_secs_f64() / period.as_secs_f64()) as usize).clamp(200, 2500);
    let mut out = vec![0.0f32; BLOCK * 2];
    let host0 = pn_audio::device::host_time_ns();
    let step = (period.as_secs_f64() * 1e9) as u64;
    let pump = |p: &Player, out: &mut [f32], k: usize| p.pump(out, host0 + step * k as u64);
    // the first second is the beginning: the ring is filled, the smoothed load settles
    let start = (1.0 / period.as_secs_f64()) as usize;
    let (t0, mut v, mut load, mut queued, mut allocs, mut turn) = (Instant::now(), vec![], vec![], vec![], 0u64, 0usize);
    let (mut turned, mut was) = (0, p.speed());
    let (mut before, mut cpu) = (0, sys::usage());
    for k in 0..start + n {
        sys::sleep_until(t0 + period * k as u32);
        if k == start {
            (before, cpu) = (p.stats().underruns, sys::usage());
        }
        if turns && k > start && k % ((0.25 / period.as_secs_f64()) as usize) == 0 {
            turn += 1;
            let at = p.position_at(host0 + step * k as u64) + Time::from_secs(0.3 * p.speed());
            p.set_speed(speeds[turn % speeds.len()], at);
        }
        let (a, t) = (crate::alloc::thread(), Instant::now());
        pump(&p, &mut out, k);
        let el = t.elapsed().as_nanos() as f64;
        if k >= start {
            allocs += (crate::alloc::thread() - a).calls;
            let st = p.stats();
            v.push(el);
            load.push(100.0 * st.load as f64);
            queued.push(st.queued as f64);
            turned += (p.speed() != was) as u32;
            was = p.speed();
        }
    }
    let used = sys::usage();
    let secs = n as f64 * period.as_secs_f64();
    c.metric("callback", Kind::Wall, &v);
    c.metric("load_pct", Kind::Ratio, &load);
    c.metric("queued", Kind::Info, &queued);
    c.value("core_pct", Kind::Ratio, 100.0 * (used.cpu_ns - cpu.cpu_ns) as f64 / (secs * 1e9));
    c.value("underruns", Kind::Count, (p.stats().underruns - before) as f64);
    c.value("allocs", Kind::Allocs, allocs as f64);
    if turns {
        c.value("turns", Kind::Info, turned as f64);
    }
    c.note("load_pct: what the mix thread needs of real time (at 16x it mixes sixteen seconds in one); core_pct: the whole process");
    Ok(())
}
pub fn add(s: &mut Suite) {
    let standard = Strip { eq: true, comp: true, crossfade: true, ..Default::default() };
    s.add(Weight::Cpu, "audio.mix.standard", "one 512-frame block: 16 tracks, 32 clips crossfading, EQ + compressor, limiter", move |c| {
        mix_case(c, &session(16, standard)?)
    });
    s.key();
    for n in [1usize, 8, 32, 64] {
        s.add(Weight::Cpu, format!("audio.mix.plain{n}"), format!("one block: {n} tracks, faders only"), move |c| {
            mix_case(c, &session(n, Strip::default())?)
        });
    }
    s.add(Weight::Cpu, "audio.mix.eq16", "one block: 16 tracks with EQ", move |c| {
        mix_case(c, &session(16, Strip { eq: true, ..Default::default() })?)
    });
    s.add(Weight::Cpu, "audio.mix.comp16", "one block: 16 tracks with compressor", move |c| {
        mix_case(c, &session(16, Strip { comp: true, ..Default::default() })?)
    });
    s.add(Weight::Cpu, "audio.mix.silent64", "one block: 64 empty tracks", |c| {
        let mut x = session(64, Strip::default())?;
        let mut q = (*x.s).clone();
        for t in &mut q.audio {
            Arc::make_mut(t).clips.clear();
        }
        x.s = Arc::new(q);
        mix_case(c, &x)
    });
    s.add(Weight::Cpu, "audio.stretch.1.25", "one block: one clip at 1.25× with preserved pitch", |c| {
        mix_case(c, &session(1, Strip { speed: 1.25, ..Default::default() })?)
    });
    s.add(Weight::Cpu, "audio.stretch.0.5", "one block: one clip at 0.5× with preserved pitch", |c| {
        mix_case(c, &session(1, Strip { speed: 0.5, ..Default::default() })?)
    });
    for f in schemas::AUDIO_FX {
        s.add(Weight::Cpu, format!("audio.fx.{}", f.id), format!("one block: one track with {}", f.en), move |c| {
            if !pn_audio::fx::supported(f.id) {
                return Err(pending(&format!("the audio effect '{}' is not implemented yet", f.id)));
            }
            mix_case(c, &session(1, Strip { fx: Some(f.id), ..Default::default() })?)
        });
    }
    s.add(Weight::Cpu, "audio.edit", "adopt an edited snapshot between two blocks (16 tracks)", move |c| {
        let x = session(16, standard)?;
        let o = RenderOpts::default();
        let mut m = Mixer::new(RATE);
        let mut out = vec![0.0f32; BLOCK * 2];
        m.render(&x.p, &x.s, 0, &mut out, &x.a, &o);
        let sch = schemas::track_audio();
        let versions: Vec<(ProjectRef, SequenceRef)> = (0..2)
            .map(|k| {
                let mut p = (*x.p).clone();
                p.track_mut(1, 10).and_then(|t| t.audio.set_f(sch, "volume", -10.0 - k as f32)).map(|()| {
                    let p = Arc::new(p);
                    let s = p.sequences[&1].clone();
                    (p, s)
                })
            })
            .collect::<Result<_>>()?;
        let mut k = 0;
        c.cpu(|| {
            k += 1;
            let (p, s) = &versions[k & 1];
            m.set_project(p, s, &o);
        });
        Ok(())
    });
    s.add(Weight::Cpu, "audio.seek", "first block after a seek (pre-roll), 16 tracks", move |c| {
        let x = session(16, standard)?;
        let o = RenderOpts::default();
        let mut m = Mixer::new(RATE);
        let mut out = vec![0.0f32; BLOCK * 2];
        let mut r = Rng::new(2);
        c.events("", c.scaled(40), |_| {
            m.render(&x.p, &x.s, r.below(20 * RATE as u64) as i64, &mut out, &x.a, &o);
            Ok(())
        })
    });
    for (id, about, hogs) in [
        ("calm", "real-time pace for seconds: blocks that miss the deadline", false),
        ("load", "the same while every core is busy with lower-priority work", true),
    ] {
        s.add(Weight::System, format!("audio.callback.{id}"), format!("16 tracks, EQ + compressor, 512 frames: {about}"), move |c| {
            let x = session(16, standard)?;
            let stop = Arc::new(AtomicBool::new(false));
            let n = std::thread::available_parallelism().map_or(8, |n| n.get());
            let hs: Vec<_> = (0..if hogs { n } else { 0 })
                .map(|_| {
                    let st = stop.clone();
                    pn_base::sys::spawn("bench.hog", pn_base::sys::Qos::Utility, move || {
                        let mut v = 1u64;
                        while !st.load(Relaxed) {
                            v = std::hint::black_box(v.wrapping_mul(6364136223846793005).rotate_left(7));
                        }
                    })
                })
                .collect();
            sys::use_performance_cores();
            let mut m = Mixer::new(RATE);
            let period = Duration::from_nanos((BLOCK as u64 * 1_000_000_000) / RATE as u64);
            let blocks_n = ((c.secs(6.0).as_secs_f64() / period.as_secs_f64()) as usize).min(2500);
            let t0 = Instant::now();
            let mut late = vec![];
            let (v, allocs) = blocks(&mut m, &x, blocks_n, |k| late.push(sys::sleep_until(t0 + period * (k as u32 + 1)).as_nanos() as f64));
            stop.store(true, Relaxed);
            for h in hs {
                let _ = h.join();
            }
            let deadline = period.as_nanos() as f64;
            c.metric("wall", Kind::Wall, &v);
            c.metric("wake_late", Kind::Wall, &late);
            c.value("allocs", Kind::Allocs, allocs as f64);
            c.value("missed", Kind::Count, v.iter().filter(|x| **x > deadline).count() as f64);
            c.value("worst_pct", Kind::Ratio, 100.0 * v.iter().fold(0.0f64, |a, b| a.max(*b)) / deadline);
            c.note("the thread has no real-time scheduling class (the product's CoreAudio thread does), so wake_late is pessimistic");
            Ok(())
        });
    }
    for v in [1.0, 4.0, 16.0, -16.0f64] {
        let id = if v < 0.0 { format!("m{}", -v) } else { v.to_string() };
        s.add(Weight::System, format!("audio.review.{id}"), format!("playing at {v}x: 16 tracks, EQ + compressor, callback and mix thread"), move |c| {
            review(c, session(16, standard)?, &[v], false)
        });
    }
    s.add(Weight::System, "audio.review.turn", "playing while the speed is turned every quarter of a second (1, 4, 16, 2, 8)", move |c| {
        review(c, session(16, standard)?, &[1.0, 4.0, 16.0, 2.0, 8.0], true)
    });
    s.add(Weight::System, "audio.offline", "offline mixdown of the standard session, all cores", move |c| {
        let x = session(16, standard)?;
        let o = RenderOpts::offline();
        let mut v = vec![];
        for _ in 0..c.scaled(6) {
            let mut m = Mixer::new(RATE);
            let mut out = vec![0.0f32; RATE as usize * 2 * 20];
            let t = Instant::now();
            m.render(&x.p, &x.s, 0, &mut out, &x.a, &o);
            v.push(20.0 / t.elapsed().as_secs_f64());
        }
        c.metric("realtime", Kind::Factor, &v);
        Ok(())
    });
    s.add(Weight::Cpu, "audio.loudness", "EBU R128 loudness of one second of stereo", |c| {
        let mut r = Rng::new(4);
        let d: Vec<f32> = (0..RATE as usize * 2).map(|_| (r.f64() as f32 - 0.5) * 0.5).collect();
        let mut l = pn_audio::loudness::Loudness::stereo(RATE as f64);
        c.cpu(|| l.push_interleaved(&d));
        Ok(())
    });
}
#[cfg(test)]
mod tests {
    use super::*;
    /// That the rows for review speeds measure what they say: the callback runs without an allocation while the speed is turned, the turns happen. How fast
    /// it is, is asked of the quiet Mac.
    #[test]
    fn the_speeds_are_turned_while_it_plays() {
        for (v, turns) in [(vec![16.0], false), (vec![-16.0], false), (vec![1.0, 4.0, 16.0, 2.0, 8.0], true)] {
            let mut c = Cx::bare(Some(Duration::from_millis(1500)));
            review(&mut c, session(1, Strip::default()).unwrap(), &v, turns).unwrap();
            assert_eq!(c.median("allocs"), 0.0, "{v:?}");
            assert!(c.median("callback") > 0.0 && c.median("load_pct") > 0.0, "{v:?}");
            if turns {
                assert!(c.median("turns") >= 3.0, "{v:?}: {}", c.median("turns"));
            }
        }
    }
}
