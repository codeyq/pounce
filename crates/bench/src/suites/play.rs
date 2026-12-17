//! The engine in motion: playback, scrubbing, export, import, frames for agents. Runs without a window; a thread plays display refresh.
use super::media::{clip, fresh_cache};
use crate::fixtures::{self, Spec};
use crate::harness::*;
use crate::result::Kind;
use crate::scene::{self, Nodes};
use crate::stats::{self, Rng};
use crate::sys;
use pn_base::*;
use pn_engine::Engine;
use pn_engine::export::{ExportSettings, JobStatus};
use pn_engine::playback::ViewSettings;
use pn_media::{AudioCodec, VideoCodec};
use pn_model::*;
use pn_render::{Quality, RenderOpts};
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub fn add(s: &mut Suite) {
    rows(s);
    playback(s);
    scrubbing(s);
    exports(s);
    frames(s);
}

// ------------------------------------------------------------------ timelines
/// What is on the timeline besides the clip itself.
#[derive(Clone, Debug, Default)]
pub struct Load {
    pub nodes: usize,
    pub layers: usize,
    pub title: bool,
    pub transitions: bool,
    /// Their schema id; None: cross_dissolve.
    pub kind: Option<&'static str>,
    /// Where a title begins (seconds) that is not there from the start.
    pub title_at: f64,
    pub nested: bool,
    /// Clips overlap with others of different rate.
    pub mixed: Vec<&'static str>,
}
fn add_media(p: &mut Project, spec: &Spec, path: &Path) -> Result<Id> {
    let mut info = pn_media::probe(path)?;
    info.color_space = spec.space.into();
    Ok(p.add_media(MediaItem { name: spec.id.into(), path: path.to_string_lossy().into_owned(), info, ..Default::default() }))
}
/// A timeline of the clip's own size and rate, `secs` long: the clip is repeated, so every repetition is a cut. Slow-motion sources above
/// 120 fps play on a 60 fps timeline, as docs/FORMATS.md has it.
pub fn timeline(spec: &Spec, path: &Path, secs: f64, l: &Load) -> Result<Project> {
    let mut p = Project::default();
    let rate = if spec.fps() > 121.0 { scene::R60 } else { spec.rate };
    let m = add_media(&mut p, spec, path)?;
    let n = p.media[&m].info.video.first().context("no video stream")?.frames.max(1);
    // variable frame rate clips count their own frames; the timeline has a fixed rate
    let len = rate.snap_down(spec.rate.from_frame(n.min(spec.frames as i64)));
    let mut medias = vec![m];
    for id in &l.mixed {
        let (sp, pa) = clip(id)?;
        medias.push(add_media(&mut p, &sp, &pa)?);
    }
    let mut tracks = vec![];
    for layer in 0..l.layers.max(1) {
        let (mut t, mut at, mut k) = (Track { id: p.new_id(), ..Default::default() }, Time::ZERO, 0);
        while at.secs() < secs {
            let med = medias[(k + layer) % medias.len()];
            let dur = if med == m { len } else { p.media[&med].info.duration.min(len) };
            let dur = rate.snap_down(dur);
            let mut c = Clip { id: p.new_id(), media: med, name: spec.id.into(), start: at, dur, ..Default::default() };
            if layer > 0 {
                let s = schemas::clip_video();
                c.video.set(s, "zoom", [0.45, 0.45, 0., 0.], None)?;
                c.video.set(s, "position", [(layer as f32 - 2.0) * 0.12 * spec.w as f32, 0.2 * spec.h as f32, 0., 0.], None)?;
            }
            if l.nodes > 0 {
                c.grade = Some(Arc::new(scene::grade(&mut p, l.nodes, Nodes::Rich, "")));
            }
            if l.transitions && k > 0 {
                let mut t = Transition { dur: rate.from_frame(rate.nominal() / 2), ..Default::default() };
                if let Some(k) = l.kind {
                    t.kind = k.into();
                }
                c.head = Some(t);
            }
            at += dur;
            k += 1;
            t.clips.push(Arc::new(c));
        }
        tracks.push(Arc::new(t));
    }
    if l.title {
        let mut t = Track { id: p.new_id(), ..Default::default() };
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Title, dur: Time::from_secs(secs), ..Default::default() };
        c.dur = rate.snap(c.dur);
        c.gen_params.set_text("text", "Interview 采访\n第一天 Day 1");
        if l.title_at > 0.0 {
            (c.start, c.dur) = (rate.snap(Time::from_secs(l.title_at)), rate.snap(Time::from_secs(1.5)));
        }
        t.clips.push(Arc::new(c));
        tracks.push(Arc::new(t));
    }
    let base = Sequence { name: "bench".into(), rate, width: spec.w, height: spec.h, ..Default::default() };
    let mut id = p.add_sequence(Sequence { video: tracks, ..base.clone() });
    if l.nested {
        let d = p.seq(id).context("sequence")?.duration();
        for _ in 0..2 {
            let (c, t) = (p.new_id(), p.new_id());
            let k = Clip { id: c, kind: ClipKind::Compound, sequence: id, dur: d, ..Default::default() };
            id = p.add_sequence(Sequence {
                video: vec![Arc::new(Track { id: t, clips: vec![Arc::new(k)], ..Default::default() })],
                ..base.clone()
            });
        }
    }
    p.active_sequence = id;
    Ok(p)
}

/// Cuts every `CUT` frames between four long-GOP files, each clip starting in the middle of a GOP where nothing of it was played before;
/// `dissolve` frames of transition at every cut.
fn cuts(nodes: usize, dissolve: i64) -> Result<Project> {
    const FILES: [&str; 4] = ["zf-uhd60-hevc10", "pocket4-uhd60-hevc10", "a7rv-uhd60-hevc422", "uhd60-hevc8"];
    const INS: [i64; 2] = [45, 110];
    const CUT: i64 = 40;
    let mut p = Project::default();
    let mut medias = vec![];
    for id in FILES {
        let (spec, path) = clip(id)?;
        medias.push(add_media(&mut p, &spec, &path)?);
    }
    let rate = clip(FILES[0])?.0.rate;
    let mut t = Track { id: p.new_id(), ..Default::default() };
    for k in 0..FILES.len() * INS.len() {
        let mut c = Clip {
            id: p.new_id(),
            media: medias[k % FILES.len()],
            start: rate.from_frame(k as i64 * CUT),
            dur: rate.from_frame(CUT),
            src_in: rate.from_frame(INS[k / FILES.len()]),
            ..Default::default()
        };
        if nodes > 0 {
            c.grade = Some(Arc::new(scene::grade(&mut p, nodes, Nodes::Rich, "")));
        }
        if dissolve > 0 && k > 0 {
            c.head = Some(Transition { dur: rate.from_frame(dissolve), ..Default::default() });
        }
        t.clips.push(Arc::new(c));
    }
    let id =
        p.add_sequence(Sequence { name: "cuts".into(), rate, width: 3840, height: 2160, video: vec![Arc::new(t)], ..Default::default() });
    p.active_sequence = id;
    Ok(p)
}
/// `n` clips of a second, every one with a grade of another kind: programs that nothing has made, this run or another (the system keeps those of other runs).
fn kinds_of_grades(spec: &Spec, path: &Path, n: usize) -> Result<Project> {
    let mut r = Rng::new(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_nanos() as u64);
    let mut p = Project::default();
    let m = add_media(&mut p, spec, path)?;
    let mut t = Track { id: p.new_id(), ..Default::default() };
    for k in 0..n {
        let mut g = scene::grade(&mut p, 4, Nodes::Rich, "");
        for x in &mut g.nodes {
            for (id, v) in [("hue", 4.0), ("lum_mix", 60.0), ("shadows", 9.0), ("highlights", -12.0), ("color_boost", 14.0)] {
                if r.below(2) == 1 {
                    x.params.set_f(schemas::node(), id, v)?
                }
            }
            if r.below(2) == 1 {
                x.curves.hue_lum = vec![[0.2, 0.55], [0.6, 0.45]]
            }
            if r.below(2) == 1 {
                x.curves.r = vec![[0.0, 0.02], [1.0, 0.98]]
            }
        }
        let c = Clip { id: p.new_id(), media: m, start: spec.rate.from_frame(k as i64 * 60), dur: spec.rate.from_frame(60), src_in: spec.rate.from_frame((k as i64 * 37) % 120), grade: Some(Arc::new(g)), ..Default::default() };
        t.clips.push(Arc::new(c));
    }
    p.active_sequence = p.add_sequence(Sequence { name: "grades".into(), rate: spec.rate, width: spec.w, height: spec.h, video: vec![Arc::new(t)], ..Default::default() });
    Ok(p)
}
/// The same timeline with a different transition at every cut.
fn kinds(mut p: Project) -> Result<Project> {
    const KINDS: [&str; 8] = ["morph_cut", "push", "spin", "film_burn", "gradient_wipe", "whip_pan", "split", "page_turn"];
    let id = p.active_sequence;
    let mut n = 0;
    for t in &mut p.seq_mut(id)?.video {
        for c in &mut Arc::make_mut(t).clips {
            if let Some(h) = &mut Arc::make_mut(c).head {
                h.kind = KINDS[n % KINDS.len()].into();
                n += 1;
            }
        }
    }
    Ok(p)
}
/// Watches, while the timeline of `cuts` plays, when the first picture that each clip needs is decoded: milliseconds before it is due.
pub fn readiness(e: &Arc<Engine>) -> Result<std::thread::JoinHandle<Vec<f64>>> {
    let (p, q) = (e.project(), e.active()?);
    let o = RenderOpts::new(3840, 2160);
    let mut due = vec![];
    let mut seen = std::collections::HashSet::new();
    for f in 0..q.frame_count() {
        let t = q.rate.from_frame(f);
        for n in pn_render::Plan::build(&p, &q, t, &o).all_needs() {
            if seen.insert(n.clip) && f > 0 {
                let s = e.frames.source(&n.path, n.stream)?;
                let i = s.frame_at(n.t);
                due.push((t, s, i));
            }
        }
    }
    let pb = e.playback.clone();
    Ok(std::thread::spawn(move || {
        let mut v = vec![f64::NAN; due.len()];
        let began = Instant::now();
        while v.iter().any(|x| x.is_nan()) && began.elapsed() < Duration::from_secs(20) {
            let now = pb.position();
            for (x, (t, s, i)) in v.iter_mut().zip(&due) {
                if x.is_nan() && s.try_get(*i).is_some() {
                    *x = (*t - now).secs() * 1e3
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        v.retain(|x| !x.is_nan());
        v
    }))
}

/// Playback hands out a picture when it is drawn. This reads one texel of it on the same queue, as the interface does next; `done` gets the time.
pub(super) fn when_drawn(f: &pn_engine::playback::ViewerFrame, done: impl FnOnce(Instant) + Send + 'static) -> Result<pn_gpu::Fence> {
    const SRC: &str = "#include <metal_stdlib>
using namespace metal;
kernel void seen(texture2d<float, access::read> t [[texture(0)]], device float4& o [[buffer(0)]]) { o = t.read(uint2(0)); }";
    let q = &pn_gpu::gpu().main;
    let pso = pn_gpu::gpu().compute_pipeline(&pn_gpu::gpu().compile("bench.seen", SRC)?, "seen", &[])?;
    let mut cmd = q.cmd("bench.seen");
    let out = q.buffer(16);
    cmd.compute("bench.seen", |e| {
        e.pipeline(&pso);
        e.tex(0, &f.tex);
        e.buf(0, &out);
        e.dispatch(1, 1)
    });
    cmd.keep(out);
    cmd.on_done(move |_| done(Instant::now()));
    Ok(cmd.commit())
}
/// Waits until the picture that `ok` accepts is drawn.
fn wait_drawn(pb: &pn_engine::playback::Playback, limit: Duration, ok: impl Fn(&pn_engine::playback::ViewerFrame) -> bool) -> Result<()> {
    let t = Instant::now();
    let f = loop {
        if let Some(f) = pb.current().filter(|f| f.complete && ok(f)) {
            break f;
        }
        ensure!(t.elapsed() < limit, "the picture never arrived");
        std::thread::sleep(Duration::from_micros(100));
    };
    when_drawn(&f, |_| ())?.wait()?;
    Ok(())
}

// ------------------------------------------------------------------ playback
/// Nothing new for `ms` after `frame`: the observer's own delay, and the pictures that waited, before and after.
pub struct Hole {
    pub frame: i64,
    /// The next one that was seen.
    pub next: i64,
    pub ms: f64,
    /// Longest delay of the observer between its ticks meanwhile.
    pub observer: f64,
    pub ahead: (u32, u32),
    pub dropped: u64,
    pub rendered: u64,
    /// Longest that the calls of the observer took meanwhile: `position`, `current`.
    pub calls: (f64, f64),
    /// Milliseconds that the playback clock ran ahead of (or fell behind) the wall between two ticks, the largest of them.
    pub clock: f64,
}
/// What the viewer showed, as seen at display refreshes.
pub struct Shown {
    /// Seconds from play() to the first new frame.
    pub start: f64,
    /// Frames that were due and never shown, after the start.
    pub missed: usize,
    pub due: usize,
    pub distinct: usize,
    /// Nanoseconds between shown frames.
    pub gaps: Vec<f64>,
    /// Where nothing new was seen for more than a frame and a half.
    pub holes: Vec<Hole>,
    /// Milliseconds the playback clock and the wall differed by between two ticks.
    pub clock: Vec<f64>,
    /// Nanoseconds from handing a frame out to its picture being drawn.
    pub drawn: Vec<f64>,
    /// What the player says itself: new pictures on the display, frames dropped.
    pub player: (u64, u64),
    /// How punctually who asked woke, and a thread of the other kind beside it.
    pub own: Wakes,
    pub beside: Option<Wakes>,
    pub complete: bool,
    pub secs: f64,
}
pub const DISPLAY_HZ: f64 = 120.0;
/// Who plays the display: asks for the picture at its refreshes.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Eye {
    /// An ordinary thread with the quality of service of the interface, woken by a sleep.
    Thread,
    /// A thread with a time constraint, woken by `mach_wait_until`.
    RealTime,
}
impl Eye {
    pub fn name(self) -> &'static str {
        match self {
            Eye::Thread => "ordinary thread, user interactive, std::thread::sleep",
            Eye::RealTime => "time-constraint thread, mach_wait_until",
        }
    }
    fn other(self) -> Eye {
        if self == Eye::Thread { Eye::RealTime } else { Eye::Thread }
    }
    /// The calling thread becomes one.
    fn take(self, hz: f64) -> Result<()> {
        match self {
            Eye::Thread => sys::use_performance_cores(),
            Eye::RealTime => ensure!(sys::real_time(1e3 / hz, 1.0, 2.0), "the system gives no time-constraint thread"),
        }
        Ok(())
    }
    fn sleep_until(self, t: Instant) -> Duration {
        if self == Eye::Thread { sys::sleep_until(t) } else { sys::wait_until(t) }
    }
}
/// How punctually a thread woke that asks for nothing, and what it would have missed.
#[derive(Clone, Debug, Default)]
pub struct Wakes {
    pub ticks: usize,
    /// Wakes more than 4, 8.3 and 16.7 milliseconds late.
    pub late: [usize; 3],
    pub max: f64,
    /// Frames that somebody who asks at these wakes never sees, although the player has all of them.
    pub lost: usize,
}
impl Wakes {
    fn add(&mut self, ms: f64) {
        self.ticks += 1;
        for (n, limit) in self.late.iter_mut().zip([4.0, 1e3 / 120.0, 1e3 / 60.0]) {
            *n += (ms > limit) as usize
        }
        self.max = self.max.max(ms)
    }
}
fn wakes(eye: Eye, hz: f64, fps: f64, stop: &std::sync::atomic::AtomicBool) -> Wakes {
    let mut w = Wakes::default();
    if eye.take(hz).is_err() {
        return w;
    }
    let (t0, mut k, mut last, mut seen) = (Instant::now(), 0u32, -1i64, 0usize);
    let first = (0.5 * fps) as i64;
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        k += 1;
        w.add(eye.sleep_until(t0 + Duration::from_secs_f64(k as f64 / hz)).as_secs_f64() * 1e3);
        let f = (t0.elapsed().as_secs_f64() * fps) as i64;
        if f > last {
            seen += (f >= first) as usize;
            last = f
        }
    }
    w.lost = ((last - first + 1).max(0) as usize).saturating_sub(seen);
    w
}
/// Plays for `secs` and watches `Playback::current` at the display rate.
pub fn play(e: &Arc<Engine>, view: (u32, u32), secs: f64) -> Result<Shown> {
    play_by(e, view, secs, Eye::Thread, false)
}
/// Plays for `secs` and watches `Playback::current` at the display rate with an eye of choice. `beside`: a thread of the other kind wakes as well and asks for nothing.
pub fn play_by(e: &Arc<Engine>, view: (u32, u32), secs: f64, eye: Eye, beside: bool) -> Result<Shown> {
    let pb = &e.playback;
    let q = e.active()?;
    pb.set_sequence(q.id);
    pb.set_view(ViewSettings { w: view.0, h: view.1, quality: Quality::Normal, ..Default::default() });
    pb.seek(Time::ZERO, false);
    // the parked first frame is on screen before the user presses play
    let t = Instant::now();
    while !pb.current().is_some_and(|f| f.complete && f.frame == 0 && f.seq == q.id) {
        ensure!(t.elapsed() < Duration::from_secs(10), "the first frame never arrived");
        std::thread::sleep(Duration::from_millis(2));
    }
    pb.reset_stats();
    perf::reset_all();
    let fps = q.rate.fps();
    // at 120 fps a 120 Hz observer would lose frames to its own timer
    let hz = if fps > 61.0 { DISPLAY_HZ * 2.0 } else { DISPLAY_HZ };
    let stop = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|sc| {
        let other = beside.then(|| sc.spawn(|| wakes(eye.other(), hz, fps, &stop)));
        let run = || eye.take(hz).and_then(|()| watch(e, secs, fps, hz, eye));
        // the ordinary one on the thread that always was it
        let r = match eye {
            Eye::Thread => run(),
            Eye::RealTime => sc.spawn(run).join().unwrap_or_else(|_| Err(anyhow!("the observer panicked"))),
        };
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let beside = other.map(|h| h.join().unwrap_or_default());
        r.map(|s| Shown { beside, ..s })
    })
}
fn watch(e: &Arc<Engine>, secs: f64, fps: f64, hz: f64, eye: Eye) -> Result<Shown> {
    let pb = &e.playback;
    let t0 = Instant::now();
    pb.play(1.0);
    let total = (secs * hz) as u32;
    let mut own = Wakes::default();
    let (mut last, mut last_at, mut start) = (0i64, t0, None);
    let (mut seen, mut gaps, mut complete) = (vec![], vec![], true);
    let (tx, rx) = std::sync::mpsc::channel();
    let (mut holes, mut slept, mut was) = (vec![], 0f64, pb.stats());
    let (mut clock, mut seen_clock, mut skew) = (vec![], (pb.position(), Instant::now()), 0f64);
    let mut calls = (0f64, 0f64);
    for k in 1..=total {
        let tick = t0 + Duration::from_secs_f64(k as f64 / hz);
        let over = eye.sleep_until(tick).as_secs_f64() * 1e3;
        own.add(over);
        slept = slept.max(over);
        let c0 = Instant::now();
        let (at, t) = (pb.position(), Instant::now());
        calls.0 = calls.0.max((t - c0).as_secs_f64() * 1e3);
        let d = ((at - seen_clock.0).secs() - (t - seen_clock.1).as_secs_f64()) * 1e3;
        (seen_clock, skew) = ((at, t), if d.abs() > f64::abs(skew) { d } else { skew });
        clock.push(d.abs());
        let f = pb.current();
        calls.1 = calls.1.max(t.elapsed().as_secs_f64() * 1e3);
        let Some(f) = f else { continue };
        if f.frame == last {
            continue;
        }
        let now = Instant::now();
        start.get_or_insert((now - t0).as_secs_f64());
        gaps.push((now - last_at).as_nanos() as f64);
        let ms = (now - last_at).as_secs_f64() * 1e3;
        let st = pb.stats();
        // a long time without a new one, or numbers that were left out, however fast (what follows a stall)
        if last > 0 && (ms > 1.6e3 / fps || f.frame > last + 1) {
            holes.push(Hole {
                frame: last,
                next: f.frame,
                ms,
                observer: slept,
                ahead: (was.ahead, st.ahead),
                dropped: (st.dropped - was.dropped) as u64,
                rendered: (st.rendered - was.rendered) as u64,
                clock: skew,
                calls,
            })
        }
        (slept, was, skew, calls) = (0.0, st, 0.0, (0.0, 0.0));
        complete &= f.complete;
        let tx = tx.clone();
        when_drawn(&f, move |at| {
            let _ = tx.send((at - now).as_nanos() as f64);
        })?;
        (last, last_at) = (f.frame, now);
        seen.push(f.frame);
    }
    let el = t0.elapsed().as_secs_f64();
    let said = pb.stats();
    pb.pause();
    drop(tx);
    let drawn = rx.iter().collect();
    // the first half second contains the start; afterwards every frame is expected
    let from = (0.5 * fps) as i64;
    let to = ((el - 0.05) * fps) as i64;
    let due = (to - from).max(0) as usize;
    let distinct = seen.iter().filter(|f| **f >= from && **f < to).count();
    Ok(Shown {
        start: start.unwrap_or(f64::NAN),
        missed: due.saturating_sub(distinct),
        due,
        distinct,
        gaps,
        holes,
        clock,
        drawn,
        player: (said.shown, said.dropped),
        own,
        beside: None,
        complete,
        secs: el,
    })
}
/// Play after the playhead has rested: when the second picture comes, and what the first second looks like. Nothing of the place was decoded
/// before.
fn starts(c: &mut Cx, e: &Arc<Engine>, view: (u32, u32), rest: Duration) -> Result<()> {
    let pb = &e.playback;
    let q = e.active()?;
    let fps = q.rate.fps();
    pb.set_sequence(q.id);
    pb.set_view(ViewSettings { w: view.0, h: view.1, quality: Quality::Normal, ..Default::default() });
    sys::use_performance_cores();
    let (mut first, mut gaps, mut late) = (vec![], vec![], 0usize);
    // the first round fills what is compiled and opened once
    for (k, at) in [0.3, 0.77, 1.45, 2.3, 3.15, 4.4, 5.6].into_iter().enumerate() {
        pb.pause();
        // whatever was on its way has arrived
        std::thread::sleep(Duration::from_millis(400));
        fresh_cache();
        let f = (at * fps) as i64;
        pb.seek(q.rate.from_frame(f), false);
        wait_drawn(pb, Duration::from_secs(10), |x| x.frame == f && x.seq == q.id)?;
        std::thread::sleep(rest);
        let t0 = Instant::now();
        pb.play(1.0);
        let (mut last, mut last_at, mut got, mut gap, mut one) = (f, t0, vec![], 0f64, None);
        while t0.elapsed() < Duration::from_secs(1) {
            sys::sleep_until(Instant::now() + Duration::from_micros(500));
            let Some(x) = pb.current().filter(|x| x.frame != last) else { continue };
            let now = Instant::now();
            match one {
                None => one = Some((now - t0).as_secs_f64() * 1e9),
                Some(_) => gap = gap.max((now - last_at).as_secs_f64() * 1e9),
            }
            ensure!(x.complete, "a frame was shown with missing media");
            got.push(x.frame);
            (last, last_at) = (x.frame, now);
        }
        // among those that came, and by the clock: a picture that stands at the end of the second is late too
        let due = ((t0.elapsed().as_secs_f64() - 0.05) * fps).floor() as i64;
        let missing = (due - got.iter().filter(|x| **x - f <= due).count() as i64).max(last - f - got.len() as i64).max(0) as usize;
        if k > 0 {
            first.push(one.unwrap_or(f64::NAN));
            gaps.push(gap);
            late += missing;
        }
    }
    pb.pause();
    ensure!(first.iter().all(|x| x.is_finite()), "playback did not start within a second");
    let ms = |v: &[f64]| v.iter().map(|x| format!("{:.0}", x / 1e6)).collect::<Vec<_>>().join(" ");
    c.note(format!("second picture after, ms: {}; longest gap of the first second, ms: {}", ms(&first), ms(&gaps)));
    c.metric("start", Kind::Wall, &first);
    c.metric("gap", Kind::Wall, &gaps);
    c.value("late", Kind::Count, late as f64);
    Ok(())
}
/// Plays a timeline and reports everything that matters about it.
fn report(c: &mut Cx, e: &Arc<Engine>, view: (u32, u32), secs: f64) -> Result<()> {
    report_by(c, e, view, secs, Eye::Thread, false)
}
/// What the engine timed itself since play, where something took long: who was it that a stall waited for.
pub fn timings(c: &mut Cx, of: &str) {
    let mut v: Vec<String> = perf::all()
        .into_iter()
        .filter(|(n, s)| s.count > 0 && (s.max >= 4.0 || n.starts_with("gpu.") || *n == "media.open_decoder" || *n == "render.encode"))
        .map(|(n, s)| format!("{n} {} times, {:.1} ms at most, {:.1} in all", s.count, s.max, s.mean * s.count.min(1024) as f32))
        .collect();
    v.sort();
    c.note(format!("{of}timed by the engine itself: {}", v.join("; ")));
}
fn report_by(c: &mut Cx, e: &Arc<Engine>, view: (u32, u32), secs: f64, eye: Eye, beside: bool) -> Result<()> {
    let (t0, u0) = (Instant::now(), sys::usage());
    let temp0 = c.telemetry.as_ref().and_then(|t| t.last());
    let r = play_by(e, view, secs, eye, beside)?;
    timings(c, "");
    c.param("asked by", eye.name());
    if beside {
        c.param("beside it, asking nothing", eye.other().name());
    }
    for (name, w) in [("own", Some(&r.own)), ("beside", r.beside.as_ref())] {
        let Some(w) = w else { continue };
        for (k, n) in ["late4", "late8", "late16"].iter().zip(w.late) {
            c.value(&format!("{name}.{k}"), Kind::Count, n as f64);
        }
        c.value(&format!("{name}.max"), Kind::Wall, w.max * 1e6);
    }
    if let Some(w) = &r.beside {
        c.value("beside.lost", Kind::Count, w.lost as f64);
    }
    let (t1, u) = (Instant::now(), sys::usage() - u0);
    // standing still costs nothing and is never late for long
    ensure!(r.distinct > 0, "no frame was shown after play(): playback did not start within {:.1} s", r.secs);
    ensure!(r.complete, "frames were shown with missing media");
    c.value("fps", Kind::Rate, r.distinct as f64 / (r.due.max(1) as f64) * e.active()?.rate.fps());
    c.value("late", Kind::Count, r.missed as f64);
    c.value("late_pct", Kind::Ratio, r.missed as f64 / r.due.max(1) as f64);
    c.value("due", Kind::Count, r.due as f64);
    c.value("player.shown", Kind::Count, r.player.0 as f64);
    c.value("player.dropped", Kind::Count, r.player.1 as f64);
    c.value("start", Kind::Wall, r.start * 1e9);
    c.metric("gap", Kind::Wall, &r.gaps);
    c.metric("drawn", Kind::Wall, &r.drawn);
    c.metric("clock", Kind::Info, &r.clock);
    if !r.holes.is_empty() {
        c.note(format!(
            "holes after frame: {}",
            r.holes
                .iter()
                .filter(|h| h.next > h.frame + 1)
                .chain(r.holes.iter().filter(|h| h.next <= h.frame + 1).take(6))
                .take(100)
                .map(|h| format!(
                    "{} -> {} ({:.0} ms, observer late {:.0} ms, in position {:.0} ms, in current {:.0} ms, clock off by {:+.0} ms, queue {} -> {}, dropped {}, \
                     rendered {})",
                    h.frame, h.next, h.ms, h.observer, h.calls.0, h.calls.1, h.clock, h.ahead.0, h.ahead.1, h.dropped, h.rendered
                ))
                .collect::<Vec<_>>()
                .join("; ")
        ));
    }
    for (name, s) in perf::all() {
        let key = match name {
            "viewer.gpu" => "gpu",
            "render.encode" => "encode",
            _ => continue,
        };
        c.metric(
            key,
            if key == "gpu" { Kind::Gpu } else { Kind::Wall },
            &[s.p50 as f64 * 1e6, s.p50 as f64 * 1e6, s.p95 as f64 * 1e6, s.p99 as f64 * 1e6],
        );
    }
    c.value("cpu_cores", Kind::Ratio, u.cpu_ns as f64 / (r.secs * 1e9));
    c.value("cpu_energy", Kind::Energy, u.energy_nj as f64 / r.secs);
    c.value("wakeups", Kind::Count, (u.idle_wakeups + u.interrupt_wakeups) as f64 / r.secs);
    c.param("view", format!("{}x{}", view.0, view.1));
    if let (Some(t), Some(a)) = (&c.telemetry.clone(), temp0) {
        let v = t.between(t0, t1);
        if let Some((_, z)) = v.last() {
            c.value("temp_start", Kind::Info, a.die_avg_c);
            c.value("temp_end", Kind::Celsius, z.die_avg_c);
            let w: Vec<f64> = v.iter().filter_map(|x| x.1.sys_w).collect();
            c.metric("power", Kind::Watts, &w);
            let g: Vec<f64> = v.iter().filter_map(|x| x.1.gpu_w).collect();
            c.metric("gpu_power", Kind::Watts, &g);
        }
    }
    Ok(())
}
pub fn engine(p: Project) -> Arc<Engine> {
    fresh_cache();
    let e = Engine::with(Document::new(p));
    // as the application does
    e.know_volumes();
    e
}
pub fn close(e: Arc<Engine>) {
    e.playback.shutdown();
    e.frames.close_all();
    fresh_cache();
}
fn rows(s: &mut Suite) {
    for spec in fixtures::specs() {
        let (id, about) = (spec.id, spec.about);
        let key = spec.key;
        s.add(
            Weight::System,
            format!("format.{id}.graded"),
            format!("{about}: playback at its own rate and size with 4 rich nodes"),
            move |c| {
                let (_, path) = clip(spec.id)?;
                let secs = c.secs(5.0).as_secs_f64();
                let e = engine(timeline(&spec, &path, secs + 1.0, &Load { nodes: 4, ..Default::default() })?);
                let r = report(c, &e, (spec.w, spec.h), secs);
                close(e);
                r
            },
        );
        if key {
            s.key()
        }
    }
}
fn soak(c: &mut Cx, eye: Eye) -> Result<()> {
    const ID: &str = "zf-uhd60-hevc10";
    let (spec, path) = clip(ID)?;
    let secs = c.opts.soak.as_secs_f64();
    let rt = eye == Eye::RealTime;
    let e = engine(timeline(&spec, &path, secs + 2.0, &Load { nodes: 4, ..Default::default() })?);
    // footprint once per second while it plays
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let st = stop.clone();
    let h = std::thread::spawn(move || {
        let (t0, mut v) = (Instant::now(), vec![]);
        while !st.load(std::sync::atomic::Ordering::Relaxed) {
            v.push((t0.elapsed().as_secs_f64(), sys::usage().footprint as f64));
            std::thread::sleep(Duration::from_millis(500));
        }
        v
    });
    let main = if rt { Some(super::system::main_wakes(secs, spec.fps())) } else { None };
    let r = report_by(c, &e, (3840, 2160), secs, eye, rt);
    if let Some(p) = main {
        super::system::main_wakes_end(c, p)
    }
    stop.store(true, std::sync::atomic::Ordering::Relaxed);
    let mem = h.join().map_err(|_| anyhow!("memory watcher panicked"))?;
    // growth after the caches have filled
    let tail: Vec<(f64, f64)> = mem.iter().copied().filter(|x| x.0 > secs * 0.4).collect();
    c.value("mem_per_minute", Kind::Info, stats::slope(&tail) * 60.0);
    c.param("seconds", format!("{secs:.0}"));
    close(e);
    r
}
fn playback(s: &mut Suite) {
    const ID: &str = "zf-uhd60-hevc10";
    let mut case = |id: &'static str, about: &'static str, l: Load, key: bool| {
        s.add(Weight::System, format!("play.4k60.{id}"), format!("4K60 HEVC 10-bit: {about}"), move |c| {
            let (spec, path) = clip(ID)?;
            let secs = c.secs(6.0).as_secs_f64();
            let e = engine(timeline(&spec, &path, secs + 1.0, &l)?);
            let r = report(c, &e, (3840, 2160), secs);
            close(e);
            r
        });
        if key {
            s.key()
        }
    };
    case("plain", "log to display only", Load::default(), false);
    case("graded", "4 rich nodes", Load { nodes: 4, ..Default::default() }, true);
    case("graded10", "10 rich nodes", Load { nodes: 10, ..Default::default() }, false);
    case("layers4", "4 layers with 4 rich nodes each", Load { nodes: 4, layers: 4, ..Default::default() }, false);
    case("transitions", "a half-second dissolve at every cut, graded", Load { nodes: 2, transitions: true, ..Default::default() }, false);
    case("titles", "graded, with a title", Load { nodes: 4, title: true, ..Default::default() }, false);
    case("nested", "compound clip in a compound clip, graded", Load { nodes: 4, nested: true, ..Default::default() }, false);
    case(
        "mixed",
        "cuts between 23.976, 59.94 intra and ProRes 4K",
        Load { nodes: 2, mixed: vec!["a7rv-uhd60-h264i", "iphone-uhd60-prores422hq"], ..Default::default() },
        false,
    );
    for (id, about, nodes, dissolve) in [
        ("cuts", "a cut every 40 frames between four long-GOP files, in the middle of their GOPs, graded", 2, 0),
        ("cut_dissolve", "the same cuts as half-second dissolves", 2, 30),
    ] {
        s.add(Weight::System, format!("play.4k60.{id}"), format!("4K60 long GOP: {about}"), move |c| {
            let secs = c.secs(5.2).as_secs_f64().min(5.2);
            let e = engine(cuts(nodes, dissolve)?);
            let ready = readiness(&e)?;
            let r = report(c, &e, (3840, 2160), secs);
            let v = ready.join().map_err(|_| anyhow!("the watcher panicked"))?;
            close(e);
            if !v.is_empty() {
                c.metric("ready", Kind::Info, &v);
                c.note(format!(
                    "first picture decoded before it is due, ms: {}",
                    v.iter().map(|x| format!("{x:.0}")).collect::<Vec<_>>().join(" ")
                ));
            }
            r
        });
    }
    s.add(Weight::System, "play.4k60.kinds", "4K60 long GOP: half-second transitions of the heaviest kinds at every cut, graded", |c| {
        let secs = c.secs(5.2).as_secs_f64().min(5.2);
        let e = engine(kinds(cuts(2, 30)?)?);
        let r = report(c, &e, (3840, 2160), secs);
        close(e);
        r
    });
    s.add(Weight::System, "play.4k60.kinds_prores", "4K60 ProRes 422 HQ: half-second transitions of the heaviest kinds, graded", |c| {
        let (spec, path) = clip("iphone-uhd60-prores422hq")?;
        let secs = c.secs(6.0).as_secs_f64();
        let e = engine(kinds(timeline(&spec, &path, secs + 1.0, &Load { nodes: 2, transitions: true, ..Default::default() })?)?);
        let r = report(c, &e, (3840, 2160), secs);
        close(e);
        r
    });
    s.add(Weight::System, "play.4k60.loop", "4K60 HEVC 10-bit graded: one second played round and round over a key frame", |c| {
        let (spec, path) = clip(ID)?;
        let secs = c.secs(5.0).as_secs_f64();
        let mut p = timeline(&spec, &path, 2.5, &Load { nodes: 4, ..Default::default() })?;
        let id = p.active_sequence;
        let (rate, marks) = (spec.rate, (25, 85));
        let q = p.seq_mut(id)?;
        (q.mark_in, q.mark_out) = (Some(rate.from_frame(marks.0)), Some(rate.from_frame(marks.1)));
        let e = engine(p);
        let pb = &e.playback;
        pb.set_sequence(id);
        pb.set_view(ViewSettings { w: 3840, h: 2160, quality: Quality::Normal, ..Default::default() });
        pb.set_loop(true);
        pb.seek(rate.from_frame(marks.0), false);
        let t = Instant::now();
        while !pb.current().is_some_and(|f| f.complete && f.frame == marks.0) {
            ensure!(t.elapsed() < Duration::from_secs(10), "the first frame never arrived");
            std::thread::sleep(Duration::from_millis(2));
        }
        sys::use_performance_cores();
        pb.reset_stats();
        pb.play(1.0);
        let (t0, mut seen, mut last, mut gaps, mut last_at, mut from) = (Instant::now(), 0, -1, vec![], Instant::now(), 0.0);
        while t0.elapsed().as_secs_f64() < secs {
            sys::sleep_until(Instant::now() + Duration::from_millis(1));
            if let Some(f) = pb.current().filter(|f| f.frame != last) {
                let now = Instant::now();
                let at = (now - t0).as_secs_f64();
                if at > 0.5 {
                    // counted from the first picture after the start
                    if seen == 0 {
                        from = at
                    } else {
                        gaps.push((now - last_at).as_nanos() as f64)
                    }
                    seen += 1
                }
                (last, last_at) = (f.frame, now)
            }
        }
        let due = ((secs - from) * rate.fps()) as i64 + 1;
        c.value("fps", Kind::Rate, (seen - 1).max(0) as f64 / (last_at - t0).as_secs_f64().max(1e-3).min(secs - from));
        c.value("late", Kind::Count, (due - seen as i64).max(0) as f64);
        c.metric("gap", Kind::Wall, &gaps);
        pb.pause();
        close(e);
        Ok(())
    });
    for (id, about, view) in [("view4k", "4K viewer", (3840, 2160)), ("viewqhd", "2560×1440 viewer", (2560, 1440))] {
        s.add(Weight::System, format!("play.8k60.{id}"), format!("8K60 HEVC 10-bit with 4 rich nodes in a {about}"), move |c| {
            let (spec, path) = clip("8k60-hevc10")?;
            let secs = c.secs(4.0).as_secs_f64();
            let e = engine(timeline(&spec, &path, secs + 1.0, &Load { nodes: 4, ..Default::default() })?);
            let r = report(c, &e, view, secs);
            close(e);
            r
        });
    }
    for (id, file, view) in [("4k60", ID, (3840, 2160)), ("8k60", "8k60-hevc10", (3840, 2160))] {
        for (rest, ms) in [("at_once", 0u64), ("rested", 600), ("rested_long", 9000)] {
            s.add(
                Weight::System,
                format!("play.start.{id}.{rest}"),
                format!(
                    "play pressed {ms} ms after the playhead was put into the middle of a GOP: the second picture, and the first second"
                ),
                move |c| {
                    let (spec, path) = clip(file)?;
                    let e = engine(timeline(&spec, &path, 8.0, &Load { nodes: 2, ..Default::default() })?);
                    let r = starts(c, &e, view, Duration::from_millis(ms));
                    close(e);
                    r
                },
            );
        }
    }
    for (id, eye, about) in [
        ("play.soak", Eye::Thread, "4K60 graded for minutes: dropped frames, memory growth, temperature, power"),
        (
            "play.rt.soak",
            Eye::RealTime,
            "play.soak asked for by a time-constraint thread; an ordinary thread and the main thread of another process wake beside it",
        ),
    ] {
        s.add(Weight::System, id, about, move |c| soak(c, eye));
    }
    s.add(
        Weight::System,
        "play.memory.loop",
        "4K60 cuts between four long-GOP files played round and round for --soak seconds, without any probe: memory by kind and by time",
        |c| {
            let secs = c.opts.soak.as_secs_f64();
            let e = engine(cuts(2, 30)?);
            let pb = &e.playback;
            pb.set_sequence(e.active()?.id);
            pb.set_view(ViewSettings { w: 3840, h: 2160, quality: Quality::Normal, ..Default::default() });
            pb.set_loop(true);
            pb.seek(Time::ZERO, false);
            std::thread::sleep(Duration::from_millis(800));
            pb.play(1.0);
            let (t0, mut v, mut next) = (Instant::now(), vec![], 0.0);
            // what was seen meanwhile: how many different pictures, and how many of the pictures were kept ones
            let (mut shown, mut last, mut kept) = (0.0, -1, e.cache.stats().memory_hits);
            // the picture that was seen last, and how long it has stood there
            let (mut since, mut stood, mut said) = (Instant::now(), 0.0f64, 0);
            while t0.elapsed().as_secs_f64() < secs {
                sys::sleep_until(Instant::now() + Duration::from_millis(8));
                if let Some(f) = pb.current().filter(|f| f.frame != last) {
                    (shown, last) = (shown + 1.0, f.frame);
                    since = Instant::now();
                    said = 0
                }
                let t = t0.elapsed().as_secs_f64();
                stood = stood.max(since.elapsed().as_secs_f64());
                if since.elapsed().as_secs_f64() > [1.0, 5.0, 30.0, f64::MAX][said] {
                    said += 1;
                    let (st, x) = (pb.state(), pb.stats());
                    c.note(format!("at {t:.1} s: frame {last} has stood for {:.1} s; playing {}, position {:.3}, transport {:.3} s, ahead {}, errors {}, rendered {}", since.elapsed().as_secs_f64(), st.playing, pb.position().secs(), st.t.secs(), x.ahead, x.errors, x.rendered));
                    eprintln!("  stood: {t:.1} s, frame {last}, playing {}, position {:.3}, ahead {}, rendered {}", st.playing, pb.position().secs(), x.ahead, x.rendered)
                }
                if t >= next {
                    let u = sys::usage();
                    let hits = e.cache.stats().memory_hits;
                    v.push([t, u.footprint as f64, pn_gpu::gpu().allocated() as f64, pn_media::cache::stats().bytes as f64, shown, (hits - kept) as f64]);
                    (shown, kept, next) = (0.0, hits, t + 5.0);
                }
            }
            pb.pause();
            close(e);
            // (a loop that stands still also has a memory that does not grow)
            c.value("stood", Kind::Wall, stood * 1e9);
            let mb = |x: f64| x / 1e6;
            let kinds = ["footprint", "gpu", "cache"];
            for (k, name) in kinds.iter().enumerate() {
                // after the first tenth the caches are full or still filling; what still grows in the last half does not end
                let late: Vec<(f64, f64)> = v.iter().filter(|x| x[0] > secs * 0.5).map(|x| (x[0], x[k + 1])).collect();
                c.value(&format!("{name}_per_minute"), Kind::Info, stats::slope(&late) * 60.0);
            }
            let step = (v.len() / 12).max(1);
            let table: Vec<String> = v
                .iter()
                .step_by(step)
                .map(|x| format!("{:.0} s: {:.0} MB, gpu {:.0}, cache {:.0}; in the 5 s before it {:.0} pictures shown, {:.0} kept ones", x[0], mb(x[1]), mb(x[2]), mb(x[3]), x[4], x[5]))
                .collect();
            c.note(table.join("; "));
            c.param("seconds", format!("{secs:.0}"));
            Ok(())
        },
    );
    s.add(
        Weight::System,
        "play.memory.repeat",
        "400 times: seek, play 0.4 s, pause (4K60 HEVC, 2 nodes): what memory is bigger at the end than after a tenth",
        |c| {
            let (spec, path) = clip(ID)?;
            let e = engine(timeline(&spec, &path, 4.0, &Load { nodes: 2, ..Default::default() })?);
            let (pb, q) = (&e.playback, e.active()?);
            pb.set_sequence(q.id);
            pb.set_view(ViewSettings { w: 2560, h: 1440, ..Default::default() });
            let mut seen = vec![];
            for k in 0..c.scaled(400) as i64 {
                pb.seek(q.rate.from_frame((k * 37) % 150), false);
                pb.play(1.0);
                let t = Instant::now();
                while t.elapsed() < Duration::from_millis(400) {
                    sys::sleep_until(Instant::now() + Duration::from_millis(8));
                    pb.current();
                }
                pb.pause();
                seen.push([sys::usage().footprint as f64, pn_gpu::gpu().allocated() as f64]);
            }
            let cached = pn_media::cache::stats();
            c.note(format!(
                "footprint / gpu MB after every 20: {}; frame cache {:.0} of {:.0} MB",
                seen.chunks(20)
                    .map(|x| format!("{:.0}/{:.0}", x.iter().map(|y| y[0]).sum::<f64>() / 20e6, x.iter().map(|y| y[1]).sum::<f64>() / 20e6))
                    .collect::<Vec<_>>()
                    .join(" "),
                cached.bytes as f64 / 1e6,
                cached.budget as f64 / 1e6
            ));
            for (k, name) in ["growth", "gpu_growth"].iter().enumerate() {
                let mean = |v: &[[f64; 2]]| v.iter().map(|x| x[k]).sum::<f64>() / v.len().max(1) as f64;
                let n = seen.len();
                c.value(name, Kind::Bytes, mean(&seen[n - n / 10..]) - mean(&seen[n / 10..n / 5]));
            }
            close(e);
            Ok(())
        },
    );
    s.add(
        Weight::System,
        "play.av_sync",
        "a flash and the beep that begins with it, by a virtual output device and a display of 60 and of 120 refreshes: how far apart they are seen and heard",
        av_sync,
    );
}
/// A film of `secs` with a white frame and a beep in every second.
fn flashes(dir: &Path, r: FrameRate, secs: i64) -> Result<Project> {
    let at = |k: i64| r.to_frame(Time::SECOND * k + r.frame_dur() - Time(1));
    let mut x = vec![0f32; secs as usize * 48000];
    for k in 1..secs {
        let a = r.from_frame(at(k)).to_scale(48000) as usize;
        x[a..a + 1440].iter_mut().enumerate().for_each(|(i, x)| *x = 0.5 * (i as f32 * 0.131).cos())
    }
    let file = dir.join("beeps.wav");
    pn_audio::offline::write_wav(&file, 48000, 1, 24, &x)?;
    let (mut p, d) = (Project::default(), Time::SECOND * secs);
    let info = MediaInfo { duration: d, audio: vec![AudioStream { codec: "pcm".into(), channels: 1, sample_rate: 48000, duration: d, ..Default::default() }], ..Default::default() };
    let m = p.new_id();
    p.add_media(MediaItem { id: m, name: "beeps.wav".into(), path: file.to_string_lossy().into(), info, ..Default::default() });
    let sound = Clip { id: p.new_id(), media: m, dur: r.from_frame(r.to_frame(d)), ..Default::default() };
    let (mut clips, mut from) = (vec![], 0);
    let ends = (1..secs).flat_map(|k| [(at(k), 0.0f32), (at(k) + 1, 1.0)]).chain([(r.to_frame(d), 0.0)]);
    for (to, light) in ends {
        let mut c = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), start: r.from_frame(from), dur: r.from_frame(to - from), ..Default::default() };
        c.gen_params.set(schemas::generator("solid").context("solid")?, "color", [light, light, light, 1.0], None)?;
        clips.push(Arc::new(c));
        from = to
    }
    let v = Track { id: p.new_id(), clips, ..Default::default() };
    let a = Track { id: p.new_id(), kind: TrackKind::Audio, clips: vec![Arc::new(sound)], ..Default::default() };
    p.active_sequence = p.add_sequence(Sequence { rate: r, width: 320, height: 180, video: vec![Arc::new(v)], audio: vec![Arc::new(a)], ..Default::default() });
    Ok(p)
}
/// The film through the player, its sound through a device that says when it is heard, its pictures at the refreshes of a display. Both are no more than clocks here: what is measured is
/// what the player gives them, not a screen.
fn av_sync(c: &mut Cx) -> Result<()> {
    use pn_audio::device::{DeviceInfo, host_time_ns, ports};
    use pn_engine::playback::Refresh;
    use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
    const LATENCY: f64 = 0.012;
    let dir = std::env::temp_dir().join(format!("pounce-bench-sync-{}", std::process::id()));
    std::fs::create_dir_all(&dir)?;
    let hw = ports::Virtual::new();
    hw.plug(DeviceInfo { latency: LATENCY, ..ports::Virtual::device("bench", 2) });
    ports::pretend(hw.clone());
    let secs = c.secs(5.0).as_secs_f64().clamp(4.0, 10.0);
    let (mut all, mut late, mut lost) = (vec![], 0usize, 0usize);
    let mut run = |r: FrameRate, hz: f64, speed: f64| -> Result<()> {
        let e = engine(flashes(&dir, r, (secs * speed).ceil() as i64 + 2)?);
        let pb = &e.playback;
        pb.set_sequence(e.active()?.id);
        pb.set_view(ViewSettings { w: 320, h: 180, quality: Quality::Normal, ..Default::default() });
        pb.seek(Time::ZERO, false);
        wait_drawn(pb, Duration::from_secs(10), |x| x.frame == 0)?;
        e.sound.player().context("a player")?;
        let stop = AtomicBool::new(false);
        // when something that is loud came, and when a white picture did (ms)
        let (heard, seen) = std::thread::scope(|sc| {
            let device = sc.spawn(|| {
                const N: u64 = 256;
                let (t0, mut v, mut last) = (host_time_ns(), vec![], f64::MIN);
                for k in 0.. {
                    let at = t0 + k * N * 1_000_000_000 / 48000;
                    std::thread::sleep(Duration::from_nanos(at.saturating_sub(host_time_ns())));
                    if stop.load(Relaxed) {
                        break;
                    }
                    let out = at + N * 1_000_000_000 / 48000;
                    for (i, f) in hw.pump(N as usize, out).unwrap_or_default().chunks(2).enumerate().filter(|f| f.1[0].abs() > 0.05) {
                        let t = out as f64 * 1e-6 + LATENCY * 1e3 + i as f64 / 48.0;
                        if t - last > 50.0 {
                            v.push(t)
                        }
                        last = t
                    }
                }
                v
            });
            sys::use_performance_cores();
            let each = 1e9 / hz;
            let (t0, mut v, mut n, mut was) = (host_time_ns() as f64 + 5e7, vec![], 0u64, (0, true));
            pb.play(speed);
            while host_time_ns() as f64 - t0 < secs * 1e9 {
                n = n.max(((host_time_ns() as f64 - t0) / each).max(0.0) as u64) + 1;
                let at = t0 + n as f64 * each;
                sys::sleep_until(Instant::now() + Duration::from_nanos((at - host_time_ns() as f64).max(0.0) as u64));
                // it is drawn for the next refresh, and comes one later
                let f = pb.current_for(Some(Refresh { at: (at + 2.0 * each) as u64, lasts: each as u64 }));
                let soon = (host_time_ns() as f64) < at + each;
                if let Some(f) = f.filter(|f| f.frame != was.0) {
                    let is = (1..).map(|k| r.to_frame(Time::SECOND * k + r.frame_dur() - Time(1))).take_while(|x| *x <= f.frame).last() == Some(f.frame);
                    if is {
                        v.push(((at + 2.0 * each) * 1e-6, soon && was.1))
                    }
                    was = (f.frame, soon)
                } else {
                    was.1 = soon
                }
            }
            pb.pause();
            stop.store(true, Relaxed);
            (device.join().unwrap_or_default(), v)
        });
        close(e);
        for b in &heard {
            match seen.iter().min_by(|x, y| (x.0 - b).abs().total_cmp(&(y.0 - b).abs())).filter(|x| (x.0 - b).abs() < 400.0 / speed) {
                Some(x) if x.1 => all.push((x.0 - b).abs() * 1e6),
                Some(_) => late += 1,
                None => lost += 1,
            }
        }
        Ok(())
    };
    let mut r = Ok(());
    for (rate, hz, speed) in [((25, 1), 60.0, 1.0), ((25, 1), 120.0, 1.0), ((24000, 1001), 60.0, 1.0), ((60, 1), 60.0, 2.0)] {
        r = r.and_then(|()| run(FrameRate::new(rate.0, rate.1), hz, speed))
    }
    ports::pretend_no_more();
    std::fs::remove_dir_all(&dir)?;
    r?;
    ensure!(all.len() >= 8, "{} flashes could be compared, {late} came while this Mac was busy, {lost} never", all.len());
    c.metric("offset", Kind::Wall, &all);
    c.value("compared", Kind::Count, all.len() as f64);
    c.value("busy", Kind::Count, late as f64);
    c.value("lost", Kind::Count, lost as f64);
    Ok(())
}

// ------------------------------------------------------------------ scrubbing
fn scrubbing(s: &mut Suite) {
    const ID: &str = "zf-uhd60-hevc10";
    for (id, about, cold) in [("graded", "random seeks with a cold frame cache", true), ("warm", "random seeks among cached frames", false)]
    {
        s.add(
            Weight::System,
            format!("play.scrub.{id}"),
            format!("4K60 HEVC long GOP, 4 rich nodes: {about}, until the exact frame is shown"),
            move |c| {
                let (spec, path) = clip(ID)?;
                let e = engine(timeline(&spec, &path, 2.0, &Load { nodes: 4, ..Default::default() })?);
                let (pb, q) = (&e.playback, e.active()?);
                pb.set_sequence(q.id);
                pb.set_view(ViewSettings { w: 2560, h: 1440, ..Default::default() });
                let n = q.frame_count();
                let mut r = Rng::new(5);
                if !cold {
                    pb.seek(Time::ZERO, false);
                    for i in 0..n {
                        e.frames.source(&path.to_string_lossy(), 0)?.get(i % spec.frames as i64)?;
                    }
                }
                let mut calls = vec![];
                let res = c.events("latency", c.scaled(60), |_| {
                    if cold {
                        fresh_cache()
                    }
                    let f = r.below(n as u64) as i64;
                    let a = sys::counters();
                    pb.seek(q.rate.from_frame(f), false);
                    calls.push((sys::counters() - a).instructions as f64);
                    wait_drawn(pb, Duration::from_secs(5), |x| x.frame == f).with_context(|| format!("frame {f}"))
                });
                // (the rest of what `latency` counts is the observer's: it looks every tenth of a millisecond)
                c.metric("call.instr", Kind::Instr, &calls);
                close(e);
                res
            },
        );
        if cold {
            s.key()
        }
    }
    for (id, about, step) in [("back", "backwards", -1), ("forward", "forwards", 1)] {
        s.add(
            Weight::System,
            format!("play.step.{id}"),
            format!("paused on 4K60 HEVC long GOP with 4 rich nodes: one frame {about} over a key frame, until it is drawn; cold cache"),
            move |c| {
                let (spec, path) = clip(ID)?;
                let e = engine(timeline(&spec, &path, 3.0, &Load { nodes: 4, ..Default::default() })?);
                let (pb, q) = (&e.playback, e.active()?);
                pb.set_sequence(q.id);
                pb.set_view(ViewSettings { w: 2560, h: 1440, ..Default::default() });
                // key frames at 0, 60 and 120: the steps go over the one at 120
                let start = if step < 0 { 130 } else { 110 };
                fresh_cache();
                pb.seek(q.rate.from_frame(start), false);
                wait_drawn(pb, Duration::from_secs(5), |x| x.frame == start)?;
                let mut v = vec![];
                for k in 1..=20 {
                    std::thread::sleep(Duration::from_millis(60));
                    let t = Instant::now();
                    pb.step_frames(step);
                    let f = start + step * k;
                    wait_drawn(pb, Duration::from_secs(5), |x| x.frame == f)?;
                    v.push(t.elapsed().as_nanos() as f64);
                }
                c.metric("latency", Kind::Wall, &v);
                c.note(format!("ms per step: {}", v.iter().map(|x| format!("{:.0}", x / 1e6)).collect::<Vec<_>>().join(" ")));
                close(e);
                Ok(())
            },
        );
    }
    s.add(
        Weight::System,
        "play.scrub.drag",
        "dragging the playhead at 60 positions per second over a long GOP: pictures shown per second",
        |c| {
            let (spec, path) = clip(ID)?;
            let e = engine(timeline(&spec, &path, 3.0, &Load { nodes: 4, ..Default::default() })?);
            let (pb, q) = (&e.playback, e.active()?);
            pb.set_sequence(q.id);
            pb.set_view(ViewSettings { w: 2560, h: 1440, ..Default::default() });
            fresh_cache();
            let (n, secs) = (q.frame_count() as f64, c.secs(2.5).as_secs_f64());
            let (t0, mut shown, mut last, mut behind) = (Instant::now(), 0, -1, vec![]);
            let steps = (secs * 60.0) as usize;
            for k in 0..steps {
                // back and forth, accelerating: 0.2 to 3 times the length of the timeline per second
                let x = (k as f64 / steps as f64 * std::f64::consts::PI * 3.0).sin().abs();
                let f = (x * (n - 1.0)) as i64;
                pb.seek(q.rate.from_frame(f), false);
                sys::sleep_until(t0 + Duration::from_secs_f64((k + 1) as f64 / 60.0));
                if let Some(x) = pb.current() {
                    if x.frame != last {
                        shown += 1;
                        last = x.frame;
                    }
                    behind.push((x.frame - f).abs() as f64);
                }
            }
            c.value("fps", Kind::Rate, shown as f64 / t0.elapsed().as_secs_f64());
            c.metric("behind_frames", Kind::Info, &behind);
            close(e);
            Ok(())
        },
    );
    s.add(
        Weight::System,
        "play.drag.picture",
        "turning a grade while paused on a 4K frame with 4 rich nodes: from the change of the project to the picture that shows it",
        |c| {
            let (spec, path) = clip(ID)?;
            let e = engine(timeline(&spec, &path, 2.0, &Load { nodes: 4, ..Default::default() })?);
            let (pb, q) = (&e.playback, e.active()?);
            pb.set_sequence(q.id);
            pb.set_view(ViewSettings { w: 2560, h: 1440, ..Default::default() });
            pb.seek(q.rate.from_frame(30), false);
            let first = Instant::now();
            while !pb.current().is_some_and(|f| f.complete && f.frame == 30) {
                ensure!(first.elapsed() < Duration::from_secs(10), "the first frame never arrived");
                std::thread::sleep(Duration::from_millis(2));
            }
            let clip = q.video[0].clips[0].id;
            let mut k = 0;
            let mut turn = || -> Result<u64> {
                k += 1;
                e.doc.gesture(|p| {
                    pn_model::edit::mutate_grade(p, q.id, clip, |g| {
                        let n = g.nodes.first_mut().context("grade without nodes")?;
                        n.params.set_f(schemas::node(), "exposure", 0.01 * (k % 90) as f32 + 0.05)
                    })
                })?;
                Ok(e.doc.revision())
            };
            e.doc.gesture_begin("Exposure");
            for _ in 0..8 {
                let rev = turn()?;
                wait_drawn(pb, Duration::from_secs(2), |f| f.rev >= rev)?;
            }
            // one step at a time
            let mut calls = vec![];
            let res = c.events("latency", c.scaled(80), |_| {
                let a = sys::counters();
                let rev = turn()?;
                calls.push((sys::counters() - a).instructions as f64);
                wait_drawn(pb, Duration::from_secs(2), |f| f.rev >= rev)
            });
            c.metric("call.instr", Kind::Instr, &calls);
            // a hand does not wait: 120 steps per second, how many pictures are drawn of it
            let (secs, t0) = (c.secs(2.0).as_secs_f64(), Instant::now());
            let (mut last, mut i) = (0, 0);
            let drawn = Arc::new(std::sync::atomic::AtomicUsize::new(0));
            while t0.elapsed().as_secs_f64() < secs {
                turn()?;
                i += 1;
                sys::sleep_until(t0 + Duration::from_secs_f64(i as f64 / 120.0));
                if let Some(f) = pb.current().filter(|f| f.rev != last) {
                    last = f.rev;
                    let n = drawn.clone();
                    when_drawn(&f, move |_| {
                        n.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    })?;
                }
            }
            c.value("fps", Kind::Rate, drawn.load(std::sync::atomic::Ordering::Relaxed) as f64 / t0.elapsed().as_secs_f64());
            e.doc.gesture_cancel();
            close(e);
            res
        },
    );
    for (id, about, speed) in [("reverse", "reverse playback", -1.0), ("fast8", "8× shuttle", 8.0)] {
        s.add(Weight::System, format!("play.4k60.{id}"), format!("4K60 HEVC 10-bit graded: {about}"), move |c| {
            let (spec, path) = clip(ID)?;
            let secs = c.secs(3.0).as_secs_f64();
            let e = engine(timeline(&spec, &path, secs * f64::max(speed, 1.0) + 2.0, &Load { nodes: 4, ..Default::default() })?);
            let (pb, q) = (&e.playback, e.active()?);
            pb.set_sequence(q.id);
            pb.set_view(ViewSettings { w: 2560, h: 1440, ..Default::default() });
            pb.seek(if speed < 0.0 { q.duration() - q.rate.frame_dur() } else { Time::ZERO }, false);
            std::thread::sleep(Duration::from_millis(200));
            pb.reset_stats();
            let t0 = Instant::now();
            pb.play(speed);
            let (mut shown, mut last) = (0, -1);
            while t0.elapsed().as_secs_f64() < secs {
                std::thread::sleep(Duration::from_micros(8333));
                if let Some(f) = pb.current() {
                    if f.frame != last {
                        shown += 1;
                        last = f.frame;
                    }
                }
            }
            pb.pause();
            c.value("fps", Kind::Rate, shown as f64 / t0.elapsed().as_secs_f64());
            close(e);
            Ok(())
        });
    }
}

// ------------------------------------------------------------------ export
fn exports(s: &mut Suite) {
    const ID: &str = "zf-uhd60-hevc10";
    let mut case = |id: &'static str, about: &'static str, codec: VideoCodec, ext: &'static str, mbps: f64, l: Load, long: f64| {
        s.add(Weight::System, format!("export.{id}"), format!("{about}, from 4K60 HEVC 10-bit, in a process that has made what the product makes at its start"), move |c| {
            let (spec, path) = clip(ID)?;
            // (the program itself is started once; what it has made by then is not a part of any film)
            if let Ok(ms) = super::first::warmed() {
                c.note(format!("shaders made at the start and awaited, not measured: {ms:.0} ms"))
            }
            let secs = if long != 0.0 { long.abs() } else { c.secs(4.0).as_secs_f64().max(1.5) };
            c.param("film", format!("{secs:.1} s"));
            let e = engine(if long < 0.0 { kinds_of_grades(&spec, &path, -long as usize)? } else { timeline(&spec, &path, secs, &l)? });
            let dir = fixtures::dir().join("tmp");
            std::fs::create_dir_all(&dir)?;
            let out = dir.join(format!("{id}.{ext}"));
            let _ = std::fs::remove_file(&out);
            let set = ExportSettings { codec, bitrate_mbps: mbps, audio: AudioCodec::None, ..Default::default() };
            let seq = e.active()?.id;
            let frames = (secs * spec.fps()) as i64;
            let range = Some((Time::ZERO, spec.rate.from_frame(frames)));
            let waited = crate::encoder::wait_turn()?;
            if waited > 0.5 {
                c.note(format!("waited {waited:.0} s for the encoder, not measured"));
            }
            pn_base::perf::reset_all();
            let u0 = sys::usage();
            let t0 = Instant::now();
            let job = e.exporter.add(seq, &out.to_string_lossy(), set, range)?;
            // when the first picture and the last one were handed to the encoder: what comes before and after does not become faster with the encoder
            let until = |far: &dyn Fn(&JobStatus) -> bool| {
                while e.exporter.wait(job, Duration::from_millis(1)).is_some_and(|s| s.live() && !far(&s))
                    && t0.elapsed() < Duration::from_secs(60)
                {}
                t0.elapsed().as_secs_f64()
            };
            let first = until(&|s| s.frames_done > 0);
            let last = until(&|s| s.frames_total > 0 && s.frames_done >= s.frames_total);
            let st = complete(&e, job)?;
            let el = t0.elapsed().as_secs_f64();
            let u = sys::usage() - u0;
            if st.state != JobState::Done {
                close(e);
                bail!("export ended as {:?}: {}", st.state, st.error)
            }
            let fps = st.frames_total as f64 / el;
            c.value("fps", Kind::Rate, fps);
            c.value("realtime", Kind::Factor, fps / spec.fps());
            c.value("start", Kind::Wall, first * 1e9);
            c.value("end", Kind::Wall, (el - last) * 1e9);
            c.value("between_realtime", Kind::Factor, (st.frames_total - 1) as f64 / (last - first).max(1e-3) / spec.fps());
            // what the thread that renders waits for, per frame
            for (name, x) in pn_base::perf::all().into_iter().filter(|x| x.0.starts_with("export.")) {
                c.value(&name[7..], Kind::Wall, x.mean as f64 * x.count as f64 / st.frames_total as f64 * 1e6);
            }
            c.value("cpu_per_frame", Kind::Cpu, u.cpu_ns as f64 / st.frames_total as f64);
            c.value("cpu_energy_per_frame", Kind::Energy, u.energy_nj as f64 / st.frames_total as f64);
            c.value("mbps", Kind::Info, st.size as f64 * 8.0 / (st.frames_total as f64 / spec.fps()) / 1e6);
            let _ = std::fs::remove_file(&out);
            close(e);
            Ok(())
        });
        s.encodes();
    };
    let graded = || Load { nodes: 4, ..Default::default() };
    case("hevc10.4k60", "HEVC 10-bit 85 Mb/s, 4 rich nodes", VideoCodec::Hevc10, "mp4", 85.0, graded(), 0.0);
    case("hevc10.4k60.film", "HEVC 10-bit 85 Mb/s, 4 rich nodes, a film of 20 s", VideoCodec::Hevc10, "mp4", 85.0, graded(), 20.0);
    case("hevc10.4k60.cuts", "HEVC 10-bit 85 Mb/s, 12 clips of a second, every one with 4 rich nodes of another kind", VideoCodec::Hevc10, "mp4", 85.0, graded(), -12.0);
    case("h264.4k60", "H.264 60 Mb/s, 4 rich nodes", VideoCodec::H264, "mp4", 60.0, graded(), 0.0);
    case("prores422hq.4k60", "ProRes 422 HQ, 4 rich nodes", VideoCodec::Prores422Hq, "mov", 0.0, graded(), 0.0);
    case("prores4444.4k60", "ProRes 4444, 4 rich nodes", VideoCodec::Prores4444, "mov", 0.0, graded(), 0.0);
    case("hevc422.4k60", "HEVC 4:2:2 10-bit, 4 rich nodes", VideoCodec::Hevc42210, "mov", 150.0, graded(), 0.0);
    case("hevc10.plain", "HEVC 10-bit 85 Mb/s, log to display only", VideoCodec::Hevc10, "mp4", 85.0, Load::default(), 0.0);
    case(
        "hevc10.layers4",
        "HEVC 10-bit 85 Mb/s, 4 layers with 4 rich nodes",
        VideoCodec::Hevc10,
        "mp4",
        85.0,
        Load { nodes: 4, layers: 4, ..Default::default() },
        0.0,
    );
    s.add(Weight::Media, "export.encode_only.hevc10", "writer alone: HEVC 10-bit 4K frames that are already there", |c| {
        encode_only(c, VideoCodec::Hevc10, "mp4")
    });
    s.encodes();
    s.add(Weight::Media, "export.encode_only.prores422hq", "writer alone: ProRes 422 HQ 4K frames that are already there", |c| {
        encode_only(c, VideoCodec::Prores422Hq, "mov")
    });
    s.encodes();
    s.add(Weight::Media, "export.encode_only.h264", "writer alone: H.264 4K frames that are already there", |c| {
        encode_only(c, VideoCodec::H264, "mp4")
    });
    s.encodes();
}
/// Waits for an export. One that takes too long is cancelled and waited for: leaving would take the encoder session down under it.
fn complete(e: &Engine, job: Id) -> Result<JobStatus> {
    let (limit, patience) = (Duration::from_secs(120), Duration::from_secs(600));
    let st = e.exporter.wait(job, limit).context("export job vanished")?;
    if !st.live() {
        return Ok(st);
    }
    eprintln!("export is still running after {} s at frame {} of {}; cancelling it", limit.as_secs(), st.frames_done, st.frames_total);
    e.exporter.cancel(job);
    let end = e.exporter.wait(job, patience).context("export job vanished")?;
    if end.live() {
        crate::encoder::mark_stuck();
        bail!(
            "export is stuck at frame {} of {} and does not react to cancelling: stop encoding on this machine",
            st.frames_done,
            st.frames_total
        )
    }
    bail!("export took longer than {} s and was cancelled at frame {} of {}", limit.as_secs(), st.frames_done, st.frames_total)
}
/// The ceiling that the media engine and the muxer set for exports.
fn encode_only(c: &mut Cx, codec: VideoCodec, ext: &str) -> Result<()> {
    let dir = fixtures::dir().join("tmp");
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(format!("encode-only.{ext}"));
    let ws = pn_media::WriterSettings { codec, bitrate: 85_000_000, audio: AudioCodec::None, ..Default::default() };
    crate::encoder::wait_turn()?;
    let mut w = pn_media::create_writer(&out, &ws)?;
    let queue = &pn_gpu::gpu().background;
    let src = super::gpu::camera_frame(3840, 2160, b"x420")?;
    let n = c.scaled(180) as i64;
    // a picture with real detail, converted once per frame like an export does
    let (p, q) = scene::layers(3840, 2160, &[scene::LayerSpec::default()], |_, _, _| {});
    let plan = pn_render::Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, ..RenderOpts::new(3840, 2160) });
    let tex = queue.texture(3840, 2160, pn_gpu::fmt::RGBA16F);
    let mut cmd = queue.cmd("bench.source");
    pn_render::Renderer::global().render(&mut cmd, &plan, &move |_: &pn_render::Need| Some(src.clone()), &tex, queue)?;
    cmd.commit().wait()?;
    let t0 = Instant::now();
    for k in 0..n {
        pn_gpu::autorelease(|| -> Result<()> {
            let pb = w.pixel_buffer()?;
            let mut cmd = queue.cmd("bench.encode");
            pn_render::to_pixel_buffer(&mut cmd, &tex, &pb, 1, pn_render::Levels::Video, k as u32 * 77 + 1)?;
            cmd.commit().wait()?;
            w.append_video(k, pb.freeze())
        })?;
    }
    w.finish()?;
    let fps = n as f64 / t0.elapsed().as_secs_f64();
    c.value("fps", Kind::Rate, fps);
    c.value("realtime", Kind::Factor, fps / 60.0);
    let _ = std::fs::remove_file(&out);
    Ok(())
}

// ------------------------------------------------------------------ frames, scopes, import
fn frames(s: &mut Suite) {
    const ID: &str = "zf-uhd60-hevc10";
    s.add(Weight::Media, "play.frame.1280", "one graded frame of a 4K timeline at 1280 px, as an agent asks for it", |c| {
        let (spec, path) = clip(ID)?;
        let e = engine(timeline(&spec, &path, 2.0, &Load { nodes: 4, ..Default::default() })?);
        let q = e.active()?;
        let (n, mut r) = (q.frame_count() as u64, Rng::new(9));
        let o = RenderOpts::new(1280, 720);
        e.render_frame(&q, Time::ZERO, &o)?;
        let res = c.events("", c.scaled(24), |_| {
            fresh_cache();
            e.render_frame(&q, q.rate.from_frame(r.below(n) as i64), &o).map(|_| ())
        });
        close(e);
        res
    });
    s.add(Weight::Cpu, "play.scope.numeric", "numeric scopes of a 960×540 frame", |c| {
        let img = pn_media::Image {
            w: 960,
            h: 540,
            px: (0..960 * 540).map(|i| [(i % 960) as f32 / 960.0, (i / 960) as f32 / 540.0, 0.3, 1.0]).collect(),
            color_space: "rec709".into(),
        };
        // counted on the GPU: this is the CPU side, upload and statistics
        c.cpu(|| pn_render::scopes::measure_image(&pn_gpu::gpu().background, &img, 100.0).map(|s| s.luma.median).ok());
        Ok(())
    });
    s.add(Weight::System, "system.import.1000", "import a folder of 1,000 movies", |c| {
        let dir = fixtures::small_files(1000)?;
        let u0 = sys::usage();
        let n = c.scaled(4).min(6);
        let mut v = vec![];
        for _ in 0..n {
            let d = Document::new(Project::default());
            let t = Instant::now();
            let rep = pn_engine::import::import(&d, &[dir.to_string_lossy().into_owned()], 0, true)?;
            v.push(t.elapsed().as_nanos() as f64);
            ensure!(rep.imported.len() == 1000, "{} of 1000 imported, {:?}", rep.imported.len(), rep.failed.first());
        }
        let u = sys::usage() - u0;
        c.metric("wall", Kind::Wall, &v);
        c.value("cpu_per_file", Kind::Cpu, u.cpu_ns as f64 / (1000.0 * n as f64));
        Ok(())
    });
    s.add(Weight::System, "system.idle.engine", "an open project doing nothing for 3 s: CPU, energy, wake-ups", |c| {
        let (spec, path) = clip(ID)?;
        let e = engine(timeline(&spec, &path, 2.0, &Load { nodes: 4, ..Default::default() })?);
        let pb = &e.playback;
        pb.set_sequence(e.active()?.id);
        pb.seek(Time::ZERO, false);
        // decoder threads retire after six seconds without work
        std::thread::sleep(Duration::from_secs(8));
        let (u0, t0) = (sys::usage(), Instant::now());
        std::thread::sleep(Duration::from_secs(3));
        let (u, el) = (sys::usage() - u0, t0.elapsed().as_secs_f64());
        c.value("cpu_pct", Kind::Ratio, 100.0 * u.cpu_ns as f64 / (el * 1e9));
        c.value("wakeups", Kind::Count, (u.idle_wakeups + u.interrupt_wakeups) as f64 / el);
        c.value("energy", Kind::Energy, u.energy_nj as f64 / el);
        c.note("includes the benchmark's own memory watcher (40 wake-ups per second) and telemetry reader (4 per second)");
        close(e);
        Ok(())
    });
}
