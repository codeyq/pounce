//! `motion_track`: what moves in the picture drives grade windows, or is told as numbers.
use super::live::Report;
use super::*;
use crate::tools::color::find_window;
use pn_model::{Keyframe, eval_keys};
use pn_vision::cloud::{TrackOptions, track_behind, track_points, track_region};
use pn_vision::keys::fit_keys;
use pn_vision::point::{Adapt, PointOptions};
use pn_vision::track::{Dof, PlaneSample, PlaneTrack, PointTrack, Status, WindowBase, WindowKeys};

/// Keys follow the measurement to this distance, picture heights (0.3 px of a 1080-line picture).
const TOLERANCE: f64 = 3e-4;
const PARTS: [&str; 4] = ["position", "scale", "rotation", "perspective"];

pub(super) fn run(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    match a.op() {
        "run" => window(app, c, a),
        "clear" => clear(app, a),
        "point" => point(app, c, a),
        "node" => super::attach::node(app, c, a),
        "attach" => super::attach::attach(app, c, a),
        _ => planar(app, c, a),
    }
}
fn window_id(a: &Args) -> Result<Id> {
    let s = a.need("target")?;
    s.strip_prefix("window:")
        .or(s.strip_prefix("mask:"))
        .and_then(parse_id)
        .with_context(|| format!("target: '{s}' is not a window; use window:<id> (grade op=get lists them)"))
}
fn find(g: &mut Grade, id: Id) -> Result<&mut Window> {
    g.nodes.iter_mut().flat_map(|n| n.windows.iter_mut()).find(|w| w.id == id).with_context(|| format!("window:{id} is gone"))
}
fn clear(app: &App, a: &Args) -> Result<Out> {
    let (seq, id) = (app.seq(a)?, window_id(a)?);
    let (owner, node) = find_window(&app.project(), &seq, id)?;
    let (_, info) = app.mutate(a, "Clear tracking", |p| {
        ed::mutate_graph(p, seq.id, owner, node, |g| {
            let w = find(g, id)?;
            schemas::TRACKED.iter().for_each(|k| w.params.reset(k));
            Ok(())
        })
    })?;
    Ok(with(info, json!({"window": format!("window:{id}")})).into())
}

// ------------------------------------------------------------------ tracking
/// Shown frames to track: the reference and how far to go.
#[derive(Copy, Clone)]
pub(super) struct Reach {
    pub at: usize,
    pub first: usize,
    pub end: usize,
}
pub(super) fn reach(app: &App, a: &Args, s: &Shot) -> Result<Reach> {
    let at = s.index(app, a, "at")?;
    let (mut first, mut end) = s.range(app, a)?;
    ensure!((first..=end).contains(&at), "at ({}) must lie between from and to", tc(&s.seq, s.shows[at].0));
    if a.str("range") == Some("frame") {
        (first, end) = (first.max(at.saturating_sub(1)), end.min(at + 1))
    }
    match a.str("direction") {
        Some("forward") => first = at,
        Some("backward") => end = at,
        _ => {}
    }
    ensure!(
        first < end,
        "there is nothing to track in that direction from {}: it is the {} frame",
        tc(&s.seq, s.shows[at].0),
        if end == at && first == at && at == 0 { "first" } else { "last" }
    );
    Ok(Reach { at, first, end })
}
/// Runs a measurement that may be stopped: `Err` only when nothing shall be kept.
pub(super) struct Stop<'a> {
    pub c: &'a Ctx<'a>,
    pub stopped: std::cell::Cell<bool>,
}
impl Stop<'_> {
    pub fn go(&self) -> bool {
        let s = (self.c.cancelled)();
        self.stopped.set(self.stopped.get() || s);
        !s
    }
    pub fn kept(&self, a: &Args) -> Result<bool> {
        // nobody waits for the part
        life::part(life::check)?;
        let s = self.stopped.get();
        ensure!(!s || a.bool("partial") != Some(false), "cancelled; nothing was written");
        Ok(s)
    }
}
/// What is followed, in places of the timeline's frame.
pub(super) enum What {
    Region(Region, Dof),
    /// The same behind something that moves on its own.
    Behind(Region, Dof, Occluder),
    Points(Vec<P2>),
    /// Points whose patterns follow their look in another way (`adapt`).
    Look(Vec<P2>, Adapt),
}
/// What lies in front: outlines by shown frame, in places of the timeline's frame.
pub(super) type Occluder = Vec<Vec<Vec<P2>>>;
/// Follows something through the shown frames of `r`; the result is in source frames.
pub(super) fn follow(c: &Ctx, s: &Shot, r: Reach, what: &What, stop: &Stop, live: Option<&Report>) -> Result<Vec<PlaneTrack>> {
    let frames = s.shows[r.first..=r.end].iter().map(|x| x.2);
    let (lo, hi, from) = (frames.clone().min().unwrap_or(0), frames.max().unwrap_or(0), s.shows[r.at].2);
    let progress = |x: f64| (c.progress)(x, "tracking");
    let ctl = Ctl { progress: &progress, cancelled: &|| false };
    if lo == hi {
        // a frozen picture does not move
        let still = PlaneSample {
            frame: lo,
            matrix: geom::Mat3::ID.0,
            status: Status::Tracked,
            confidence: 1.0,
            inliers: 0,
            visible: 0,
            residual: 0.0,
        };
        return Ok(vec![PlaneTrack {
            reference: lo,
            aspect: 1.0,
            center: [0.5; 2],
            radius: 0.1,
            dof: Dof::TRANSLATION,
            samples: vec![still],
        }]);
    }
    match what {
        What::Region(region, dof) => {
            let o = TrackOptions { dof: *dof, ..Default::default() };
            Ok(vec![track_region(&s.f.src, &s.region(region, r.at), from, lo, hi, &o, &ctl, |x, points| {
                if let Some(l) = live {
                    l.region(x, points)
                }
                stop.go()
            })?])
        }
        What::Behind(region, dof, hidden) => {
            let o = TrackOptions { dof: *dof, ..Default::default() };
            // in the source frames that are shown
            let mut by: std::collections::HashMap<i64, Vec<Vec<P2>>> = Default::default();
            for (i, x) in s.shows.iter().enumerate() {
                let m = s.to_source(i);
                by.insert(x.2, hidden.get(i).map_or(vec![], |l| l.iter().map(|o| o.iter().map(|p| geom::apply(&m, *p)).collect()).collect()));
            }
            let at = |f: i64| by.get(&f).cloned().unwrap_or_default();
            Ok(vec![track_behind(&s.f.src, &s.region(region, r.at), from, lo, hi, &o, &at, &ctl, |x, points| {
                if let Some(l) = live {
                    l.region(x, points)
                }
                stop.go()
            })?])
        }
        What::Points(p) | What::Look(p, _) => {
            let adapt = if let What::Look(_, a) = what { *a } else { Adapt::default() };
            let po = PointOptions { adapt, ..Default::default() };
            let m = s.to_source(r.at);
            let p: Vec<P2> = p.iter().map(|p| geom::apply(&m, *p)).collect();
            let t = track_points(&s.f.src, &p, from, lo, hi, 1920, &po, &ctl, |i, now| {
                if let Some(l) = live {
                    l.points(i, now)
                }
                stop.go()
            })?;
            t.iter().map(|t| t.plane(0.05).context("the point was not found")).collect()
        }
    }
}
/// The same motion in the timeline's frame, numbered by shown frames. The clip's own transform and its stabilisation are part of it.
pub(super) fn on_screen(s: &Shot, r: Reach, t: &PlaneTrack, region: &Region) -> PlaneTrack {
    let aspect = s.aspect();
    let radius = (geom::area(&region.outline_px(aspect, 1.0)) / std::f64::consts::PI).sqrt();
    let from = s.to_source(r.at);
    let mut out = PlaneTrack { reference: r.at as i64, aspect, center: region.center(), radius, dof: t.dof, samples: vec![] };
    let mut add = |i: usize| -> bool {
        let Some(x) = t.at(s.shows[i].2) else { return false };
        let m = geom::compose(&geom::inverse(&s.to_source(i)), &geom::compose(&geom::Mat3(x.matrix), &from));
        out.push(PlaneSample { frame: i as i64, matrix: m.0, ..*x });
        true
    };
    // a stopped job ends somewhere: what hangs together with the reference counts
    let _ = (r.at..=r.end).all(&mut add) | (r.first..r.at).rev().all(&mut add);
    out
}
/// Runs of shown frames whose samples match.
fn runs(s: &Shot, t: &PlaneTrack, f: impl Fn(&PlaneSample) -> bool) -> Vec<Value> {
    let mut v: Vec<(i64, i64)> = vec![];
    for x in t.samples.iter().filter(|x| f(x)) {
        match v.last_mut() {
            Some(l) if l.1 + 1 == x.frame => l.1 = x.frame,
            _ => v.push((x.frame, x.frame)),
        }
    }
    v.iter().map(|(a, b)| json!({"from": s.time(*a as usize), "to": s.time(*b as usize)})).collect()
}
pub(super) fn summary(s: &Shot, t: &PlaneTrack) -> Value {
    let (a, b) = (t.samples.first().map_or(0, |x| x.frame), t.samples.last().map_or(0, |x| x.frame));
    json!({
        "from": s.time(a as usize), "to": s.time(b as usize), "frames": t.samples.len(),
        "confidence": round(t.samples.iter().map(|x| x.confidence).fold(1.0, f32::min) as f64, 3),
        "weak": runs(s, t, |x| x.status == Status::Weak), "lost": runs(s, t, |x| x.status == Status::Lost),
    })
}

// ------------------------------------------------------------------ windows
fn window(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let (seq, id) = (app.seq(a)?, window_id(a)?);
    let p = app.project();
    let (owner, node) = find_window(&p, &seq, id)?;
    ensure!(
        seq.clip(owner).is_some(),
        "window:{id} belongs to the grade of {}; only the window of a clip can follow its picture",
        if owner == seq.id { "the timeline" } else { "a group" }
    );
    let asked = a.get("write").map(|_| a.strings("write"));
    for w in asked.iter().flatten() {
        ensure!(PARTS.contains(&w.as_str()), "write: '{w}' is not one of {}", PARTS.join(", "))
    }
    let s = Shot::open(app, &seq, owner)?;
    let g = s.clip.grade.as_ref().context("the clip has no grade")?;
    let win = g.nodes.iter().flat_map(|n| &n.windows).find(|w| w.id == id).context("no such window")?;
    let r = reach(app, a, &s)?;
    let key = s.shows[r.at].1;
    let region = Region::of_window(win, key, s.aspect());
    let model = a.str("model").unwrap_or("region");
    // a window that is tilted already stays so, whatever is measured
    let tilted = !geom::Tracked::of(win, key, s.aspect()).plain() || ["track_shear", "track_persp"].iter().any(|k| win.params.animated(k));
    ensure!(
        model == "planar" || tilted || !asked.iter().flatten().any(|w| w == "perspective"),
        "write: perspective is measured with model=planar; model={model} gives position, scale and rotation"
    );
    let write = asked.unwrap_or_else(|| PARTS.iter().filter(|k| **k != "perspective" || model == "planar" || tilted).map(|k| k.to_string()).collect());
    let what = match model {
        "region" => What::Region(region.clone(), Dof::SIMILARITY),
        "planar" => What::Region(region.clone(), Dof::PERSPECTIVE),
        _ => {
            let p = points(a, "points")?;
            ensure!(p.len() <= 2, "points: a window follows one or two points, got {}", p.len());
            What::Points(if p.is_empty() { vec![region.center()] } else { p })
        }
    };
    let stop = Stop { c, stopped: Default::default() };
    let live = Report::new(&p.uuid, id, &s, r.at, &region);
    let measured = match &what {
        What::Points(p) if p.len() == 2 => {
            // both at once, then as one pose
            let t = pair(c, &s, r, p, &stop, &live)?;
            on_screen(&s, r, &t, &region)
        }
        w => on_screen(&s, r, &follow(c, &s, r, w, &stop, Some(&live))?[0], &region),
    };
    drop(live);
    let stopped = stop.kept(a)?;
    let able = match &what {
        What::Points(p) if p.len() < 2 && !tilted => vec!["position"],
        _ => PARTS.to_vec(),
    };
    let parts: Vec<&str> = able.into_iter().filter(|k| write.iter().any(|w| w == k)).collect();
    ensure!(!parts.is_empty(), "a single point gives a position and nothing else, but write asks for {}", write.join(", "));
    // frames beyond the last one that was found keep what they have
    let found = |x: &PlaneSample| x.status != Status::Lost;
    ensure!(
        measured.samples.iter().any(|x| found(x) && x.frame != measured.reference),
        "nothing could be followed from {}: there is too little detail under the window, or it changes too fast; enlarge the window, use model=point or start from another frame",
        tc(&seq, s.shows[r.at].0)
    );
    let (a0, b0) = (measured.samples.iter().position(found).unwrap_or(0), measured.samples.iter().rposition(found).unwrap_or(0));
    let at: Vec<(Time, i64)> = measured.samples[a0..=b0].iter().map(|x| (s.shows[x.frame as usize].1, x.frame)).collect();
    let base = if tilted || write.iter().any(|w| w == "perspective") { WindowBase::tilted(win, key, s.aspect()) } else { WindowBase::of(win, key) };
    let keys = measured.window_keys(&at, base, TOLERANCE);
    let frames: Vec<Time> = s.shows.iter().map(|x| x.1).collect();
    // (the part that was followed before it was stopped, when it may be kept)
    let written = life::part(|| {
        app.mutate(a, "Track window", |p| {
            bound::same(p, seq.id, &s.clip, bound::Same::Part)?;
            ed::mutate_graph(p, seq.id, owner, node, |g| write_keys(&mut find(g, id)?.params, &keys, &parts, &frames))
        })
    });
    let (_, info) = bound::kept(written, || "The track is not kept: motion_track(op=run) follows again".into())?;
    let count = |k: &[Keyframe]| k.len();
    Ok(with(
        info,
        with(
            summary(&s, &measured),
            json!({
                "window": format!("window:{id}"), "model": model, "at": s.time(r.at), "written": parts, "stopped": stopped,
                "keys": {"track_pos": count(&keys.pos), "track_scale": count(&keys.scale), "track_rotation": count(&keys.rotation), "track_shear": count(&keys.shear), "track_persp": count(&keys.persp)},
                "error_px": round(keys.error * 1080.0, 3),
            }),
        ),
    )
    .into())
}
/// Two points as one motion with size and angle.
fn pair(c: &Ctx, s: &Shot, r: Reach, p: &[P2], stop: &Stop, live: &Report) -> Result<PlaneTrack> {
    let frames = s.shows[r.first..=r.end].iter().map(|x| x.2);
    let (lo, hi, from) = (frames.clone().min().unwrap_or(0), frames.max().unwrap_or(0), s.shows[r.at].2);
    let m = s.to_source(r.at);
    let p: Vec<P2> = p.iter().map(|p| geom::apply(&m, *p)).collect();
    let progress = |x: f64| (c.progress)(x, "tracking");
    let ctl = Ctl { progress: &progress, cancelled: &|| false };
    let t = track_points(&s.f.src, &p, from, lo, hi, 1920, &PointOptions::default(), &ctl, |i, now| {
        live.points(i, now);
        stop.go()
    })?;
    PointTrack::pair(&t[0], &t[1]).context("the two points are in the same place")
}
pub(super) fn write_keys(p: &mut ParamSet, k: &WindowKeys, parts: &[&str], frames: &[Time]) -> Result<()> {
    if parts.contains(&"position") {
        splice::<2>(p, "track_pos", &k.pos, frames, [1e-4; 2])?
    }
    if parts.contains(&"scale") {
        splice::<1>(p, "track_scale", &k.scale, frames, [5e-4])?
    }
    if parts.contains(&"rotation") {
        splice::<1>(p, "track_rotation", &k.rotation, frames, [0.02])?
    }
    if parts.contains(&"perspective") {
        splice::<2>(p, "track_shear", &k.shear, frames, [5e-4; 2])?;
        splice::<2>(p, "track_persp", &k.persp, frames, [1e-3; 2])?
    }
    Ok(())
}
/// Puts new keys in place of what a parameter did over their span. The other frames keep the value they had: the old curve is cut, not bent.
fn splice<const N: usize>(p: &mut ParamSet, id: &str, new: &[Keyframe], frames: &[Time], tol: [f64; N]) -> Result<()> {
    let s = schemas::window();
    let (Some(a), Some(b)) = (new.first().map(|k| k.t), new.last().map(|k| k.t)) else { return Ok(()) };
    let old: Vec<Keyframe> = p.keys(id).map(|k| k.to_vec()).unwrap_or_default();
    let cut = |t: &[Time]| -> Vec<Keyframe> {
        let v: Vec<[f64; N]> = t
            .iter()
            .map(|t| {
                let v = eval_keys(&old, *t, false);
                std::array::from_fn(|c| v[c] as f64)
            })
            .collect();
        fit_keys(t, &v, tol)
    };
    let inner = |x: Time, y: Time| frames.iter().copied().filter(move |t| *t > x && *t < y);
    let mut keys: Vec<Keyframe> = old.iter().filter(|k| k.t < a).copied().collect();
    if let Some(l) = keys.pop() {
        let t: Vec<Time> = std::iter::once(l.t).chain(inner(l.t, a)).collect();
        keys.extend(cut(&t));
    }
    keys.extend_from_slice(new);
    let after: Vec<Keyframe> = old.iter().filter(|k| k.t > b).copied().collect();
    if let Some(f) = after.first() {
        let t: Vec<Time> = inner(b, f.t).chain([f.t]).collect();
        let mut v = cut(&t);
        v.pop();
        keys.extend(v);
        keys.extend(after);
    }
    if keys.iter().all(|k| k.v == keys[0].v) {
        p.reset(id);
        return p.set(s, id, keys[0].v, None);
    }
    p.set_keys(s, id, keys)
}

// ------------------------------------------------------------------ numbers
/// Frames listed in an answer.
fn listed(a: &Args, t: &PlaneTrack) -> Vec<PlaneSample> {
    let n = a.u32("every").map_or_else(|| t.samples.len().div_ceil(60).max(1), |n| n as usize);
    let last = t.samples.len().saturating_sub(1);
    t.samples.iter().enumerate().filter(|(i, x)| i % n == 0 || *i == last || x.frame == t.reference).map(|x| *x.1).collect()
}
fn place(p: P2) -> Value {
    json!([round(p[0], 5), round(p[1], 5)])
}
/// How patterns follow the look of what they are on.
pub(super) fn adapt(a: &Args) -> Adapt {
    match a.str("adapt") {
        Some("never") => Adapt::Never,
        Some("every") => Adapt::Every,
        _ => Adapt::Change,
    }
}
fn point(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let s = Shot::open(app, &seq, a.clip("clip", app, &seq)?)?;
    let p = points(a, "points")?;
    ensure!((1..=64).contains(&p.len()), "points: give 1 to 64 places [x, y] in the picture");
    let r = reach(app, a, &s)?;
    let stop = Stop { c, stopped: Default::default() };
    let what = What::Look(p.clone(), adapt(a));
    let tracks = follow(c, &s, r, &what, &stop, None)?;
    let stopped = stop.kept(a)?;
    let out: Vec<Value> = p
        .iter()
        .enumerate()
        .map(|(n, p)| {
            let t = on_screen(&s, r, &tracks[n.min(tracks.len() - 1)], &Region::Ellipse { center: *p, size: [0.02; 2], rotation: 0.0 });
            let path: Vec<Value> = listed(a, &t)
                .iter()
                .map(|x| json!({"s": round(s.shows[x.frame as usize].0.secs(), 4), "p": place(geom::apply(&geom::Mat3(x.matrix), *p))}))
                .collect();
            with(summary(&s, &t), json!({"point": place(*p), "path": path}))
        })
        .collect();
    let mut o = json!({"clip": cid(s.clip.id), "at": s.time(r.at), "stopped": stopped, "points": out});
    if a.get("export").is_some() {
        let region = |p: P2| Region::Ellipse { center: p, size: [0.02; 2], rotation: 0.0 };
        let all: Vec<PlaneTrack> = p.iter().zip(&tracks).map(|(p, t)| on_screen(&s, r, t, &region(*p))).collect();
        let t = super::attach::joined(&s, r, &p, &all, Dof::SIMILARITY).context("the points are in the same place")?;
        o = with(super::attach::export(app, a, &s, &p, &t)?, o)
    }
    Ok(o.into())
}
fn planar(app: &App, c: &Ctx, a: &Args) -> Result<Out> {
    let seq = app.seq(a)?;
    let s = Shot::open(app, &seq, a.clip("clip", app, &seq)?)?;
    let p = points(a, "points")?;
    ensure!((3..=64).contains(&p.len()), "points: give the outline of a flat thing, at least 3 places [x, y] (4 corners of a screen)");
    let r = reach(app, a, &s)?;
    let region = Region::Polygon(p.clone());
    let stop = Stop { c, stopped: Default::default() };
    let dof = super::attach::motion(a)?.unwrap_or(Dof::PERSPECTIVE);
    let t = follow(c, &s, r, &super::attach::region_behind(app, a, &s, region.clone(), dof)?, &stop, None)?;
    let stopped = stop.kept(a)?;
    let t = on_screen(&s, r, &t[0], &region);
    let path: Vec<Value> = listed(a, &t)
        .iter()
        .map(|x| {
            let m = geom::Mat3(x.matrix);
            json!({"s": round(s.shows[x.frame as usize].0.secs(), 4), "points": p.iter().map(|p| place(geom::apply(&m, *p))).collect::<Vec<_>>()})
        })
        .collect();
    Ok(with(summary(&s, &t), json!({"clip": cid(s.clip.id), "at": s.time(r.at), "stopped": stopped, "path": path})).into())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn curve(p: &ParamSet, id: &str, t: &[Time]) -> Vec<[f32; 2]> {
        t.iter().map(|t| p.keys(id).map(|k| eval_keys(k, *t, false)).map_or([0.0; 2], |v| [v[0], v[1]])).collect()
    }
    #[test]
    fn new_keys_replace_their_span_and_nothing_else() {
        let r = FrameRate::new(25, 1);
        let frames: Vec<Time> = (0..100).map(|i| r.from_frame(i)).collect();
        let s = schemas::window();
        let mut p = ParamSet::default();
        // an eased move over the whole clip
        let mut a = Keyframe::vec(frames[0], [0.0, 0.1, 0.0, 0.0]);
        (a.interp, a.ease) = (pn_model::Interp::Bezier, [0.6, 0.0, 0.2, 1.0]);
        p.set_keys(s, "track_pos", vec![a, Keyframe::vec(frames[99], [0.5, -0.2, 0.0, 0.0])]).unwrap();
        let before = curve(&p, "track_pos", &frames);
        let new: Vec<Keyframe> = [40, 50, 60].iter().map(|i| Keyframe::vec(frames[*i], [0.9, 0.9, 0.0, 0.0])).collect();
        splice::<2>(&mut p, "track_pos", &new, &frames, [1e-4; 2]).unwrap();
        let after = curve(&p, "track_pos", &frames);
        for i in 0..100 {
            if (40..=60).contains(&i) {
                assert_eq!(after[i], [0.9, 0.9], "{i}");
            } else {
                assert!((0..2).all(|c| (after[i][c] - before[i][c]).abs() < 2e-4), "{i}: {:?} {:?}", after[i], before[i]);
            }
        }
        assert!(p.keys("track_pos").unwrap().len() < 20, "{}", p.keys("track_pos").unwrap().len());
        // nothing before and a motion that stands still: a value, not keys
        let mut p = ParamSet::default();
        splice::<1>(&mut p, "track_scale", &[Keyframe::new(frames[3], 1.5), Keyframe::new(frames[9], 1.5)], &frames, [1e-3]).unwrap();
        assert!(!p.animated("track_scale") && p.f(s, schemas::wp::TRACK_SCALE, Time::ZERO) == 1.5);
        // from a value that was set by hand, forward only: earlier frames hold it
        let mut p = ParamSet::default();
        p.set(s, "track_pos", [0.2, 0.0, 0.0, 0.0], None).unwrap();
        let new = [Keyframe::vec(frames[50], [0.2, 0.0, 0.0, 0.0]), Keyframe::vec(frames[99], [0.4, 0.0, 0.0, 0.0])];
        splice::<2>(&mut p, "track_pos", &new, &frames, [1e-4; 2]).unwrap();
        assert_eq!(curve(&p, "track_pos", &frames)[10], [0.2, 0.0]);
    }
}
