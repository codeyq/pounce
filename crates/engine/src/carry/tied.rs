//! Media whose pictures lie beside those of a recording, frame by frame: its mattes, those that nodes of its clips take, the second pictures of their effects. When a
//! recording is cut, or another file takes its place, they stay where they lay.
use pn_base::*;
use pn_model::mattes::{self, Attached};
use pn_model::*;
use std::collections::BTreeSet;
use std::sync::Arc;

fn rate(m: &MediaItem) -> Option<FrameRate> {
    m.info.video.first().map(|v| v.rate).filter(|r| r.num > 0 && r.den > 0)
}
/// Moving pictures that clips of a recording show beside it, attached to it or not.
fn beside(p: &Project, id: Id) -> BTreeSet<Id> {
    let Some(m) = p.media.get(&id) else { return Default::default() };
    let mut v: BTreeSet<Id> = m.mattes.iter().map(|a| a.media).chain(m.grades.iter().flat_map(|g| mattes::of_grade(g))).collect();
    let shown = p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).chain(p.story.variants.values().flat_map(|v| v.made.values())).chain(p.media.values().filter_map(|m| m.original.as_ref()));
    for c in shown.filter(|c| c.kind == ClipKind::Media && c.media == id || c.takes.iter().any(|t| t.media == id)) {
        v.extend(c.fx.iter().filter_map(mattes::second).chain(mattes::of_clip(c)));
        v.extend(p.groups.iter().filter(|g| c.group != 0 && g.id == c.group).flat_map(|g| g.graphs()).flat_map(|g| mattes::of_grade(g)))
    }
    v.retain(|k| *k != id && p.media.get(k).is_some_and(|k| k.info.has_video() && !k.info.is_still()));
    v
}
/// How much later in it each moment of a recording is.
fn later(m: &MediaItem, k: &MediaItem) -> Time {
    m.mattes.iter().find(|a| a.media == k.id).map_or(Time::ZERO, |a| m.matte_by(a, k).1)
}
/// From where on a recording can be cut so that everything beside it is on whole frames still: `t`, or a little before it.
pub fn from(p: &Project, id: Id, t: Time) -> Time {
    let Some(m) = p.media.get(&id) else { return t };
    let all: Vec<(FrameRate, Time)> = beside(p, id).iter().filter_map(|k| p.media.get(k)).filter_map(|k| Some((rate(k)?, later(m, k)))).collect();
    let own = rate(m).filter(|_| m.info.video.first().is_some_and(|v| !v.vfr));
    let mut t = t.max(Time::ZERO);
    for _ in 0..256 {
        let mut x = own.map_or(t, |r| r.snap_down(t));
        for (r, l) in &all {
            x = x.min(r.snap_down(x + *l) - *l)
        }
        if x == t || x <= Time::ZERO {
            return x.max(Time::ZERO);
        }
        t = x
    }
    Time::ZERO
}
/// After the recording `id` was cut by `d` in front, or another file took its place (`was`: before).
pub fn keep(was: &Project, p: &mut Project, id: Id, d: Time) {
    let all: Vec<Id> = p.media.values().filter(|m| m.id == id || m.mattes.iter().any(|a| a.media == id)).map(|m| m.id).collect();
    for own in all {
        let (Some(m0), Some(m)) = (was.media.get(&own), p.media.get(&own)) else { continue };
        let by = |k: Id| (if own == id { d } else { Time::ZERO }) - if k == id { d } else { Time::ZERO };
        let mut list = m.mattes.clone();
        for (a0, a) in m0.mattes.iter().zip(&mut list).filter(|(a0, a)| a0.media == a.media && (own == id || a.media == id)) {
            let (Some(k0), Some(k)) = (was.media.get(&a.media), p.media.get(&a.media)) else { continue };
            let want = m0.matte_by(a0, k0).1 + by(a.media);
            if let Some(r) = rate(k).filter(|_| m.matte_by(a, k).1 != want) {
                a.offset = Some(r.to_frame_round(want))
            }
        }
        // (what lies beside it without being attached begins where it begins)
        if own == id && d.0 != 0 {
            for k in beside(was, id).iter().filter(|k| !m0.mattes.iter().any(|a| a.media == **k)) {
                if let Some(r) = p.media.get(k).and_then(|k| rate(k)) {
                    list.push(Attached { media: *k, offset: Some(r.to_frame_round(d)), ..Default::default() })
                }
            }
        }
        if list != m.mattes && let Ok(m) = p.media_mut(own) {
            m.mattes = list
        }
    }
}
/// Strokes over masks, which are for frames of the recording.
pub fn strokes(g: &mut Arc<Grade>, by: i64, of: impl Fn(Id) -> bool) {
    let hit = |w: &Window| w.paint.iter().any(|s| of(s.media));
    if !g.nodes.iter().any(|n| n.windows.iter().any(hit)) {
        return;
    }
    for s in Arc::make_mut(g).nodes.iter_mut().flat_map(|n| &mut n.windows).flat_map(|w| &mut w.paint).filter(|s| of(s.media)) {
        let s = Arc::make_mut(s);
        (s.frame, s.first, s.last) = (s.frame + by, s.first + by, s.last + by)
    }
}
/// What an effect has written down of frames of the recording that its clip shows: a surface that it follows, marks that were mended by hand.
pub fn effect(kind: &str, set: &mut ParamSet, by: i64) {
    match kind {
        "surface" => {
            if let Some(mut o) = surface(set) {
                (o.frame, o.first, o.last) = (o.frame + by, o.first + by, o.last + by);
                set.set_text("track", &serde_json::to_string(&o).unwrap_or_default())
            }
        }
        "dust" => {
            let Ok(mut v) = serde_json::from_str::<Vec<Vec<f64>>>(set.text("stamps")) else { return };
            v.iter_mut().filter_map(|s| s.first_mut()).for_each(|f| *f += by as f64);
            set.set_text("stamps", &serde_json::to_string(&v).unwrap_or_default())
        }
        _ => {}
    }
}
fn surface(set: &ParamSet) -> Option<Outline> {
    serde_json::from_str(set.text("track")).ok()
}
/// What was found in the recording for a clip, in frames of it: outlines of windows, surfaces that effects follow.
fn found(c: &Clip) -> Vec<Outline> {
    let grades = || c.grade.iter().chain(&c.versions).flat_map(|g| &g.nodes);
    let mut v: Vec<Outline> = grades().flat_map(|n| &n.windows).filter_map(|w| w.outline.clone()).collect();
    v.extend(c.fx.iter().map(|f| (&*f.kind, &f.params)).chain(grades().map(|n| (&*n.fx, &n.params))).filter(|x| x.0 == "surface").filter_map(|x| surface(x.1)));
    v
}
/// The frames that these need: what was found can be found again only there.
pub fn frames(c: &Clip) -> Option<(i64, i64)> {
    let v: Vec<Outline> = found(c).into_iter().filter(|o| o.first <= o.last).collect();
    let (a, b) = (v.iter().map(|o| o.first.min(o.frame)).min()?, v.iter().map(|o| o.last.max(o.frame)).max()?);
    Some((a.max(0), b))
}
/// Another file is going to take the place of the recording `id` (`now`: the project with it), a picture `by` frames later: measurements of it (stabilisation, outlines of
/// people and things, depth) go along. One that cannot be is made again, as on another Mac, and is said there.
pub fn measured(was: &Project, now: &Project, id: Id, by: i64) {
    let (Some(m0), Some(m1)) = (was.media.get(&id), now.media.get(&id)) else { return };
    let (from, to) = (m0.pictured(), m1.pictured());
    if from == to || from == 0 || to == 0 {
        return;
    }
    let frames = m1.info.video.first().map_or(0, |v| v.frames);
    let clips = |p: &Project| -> Vec<ClipRef> { p.sequences.values().flat_map(|s| s.tracks()).flat_map(|t| &t.clips).chain(p.media.values().filter_map(|m| m.original.as_ref())).cloned().collect() };
    let mut seen = BTreeSet::new();
    for (c0, c1) in clips(was).iter().zip(&clips(now)).filter(|(a, b)| a.id == b.id && a.kind == ClipKind::Media && a.media == id) {
        let mut r = vec![];
        let stabs = |c: &ClipRef| c.stabilization.iter().cloned().chain(c.takes.iter().filter(|t| t.media == id).filter_map(|t| t.stabilization.clone())).collect::<Vec<_>>();
        for (a, b) in stabs(c0).iter().zip(&stabs(c1)) {
            r.push(pn_vision::stabilize::follow((from, a), (to, b), c0.stream, by))
        }
        for (a, b) in found(c0).iter().zip(&found(c1)) {
            r.push(pn_vision::mask::follow((from, a), (to, b), c0.stream, by, (0, frames - 1)))
        }
        // (of no frames of their own: the same for all clips of it)
        let groups = was.groups.iter().filter(|g| c0.group != 0 && g.id == c0.group).flat_map(|g| g.graphs()).flat_map(|g| &g.nodes).flat_map(|n| &n.windows).filter_map(|w| w.outline.clone());
        for o in pn_render::mattes::wanted(was, c0).into_iter().chain(groups).filter(|o| o.first > o.last) {
            if seen.insert(serde_json::to_string(&(c0.stream, &o)).unwrap_or_default()) {
                r.push(pn_vision::mask::follow((from, &o), (to, &o), c0.stream, by, (0, frames - 1)))
            }
        }
        for e in r.into_iter().filter_map(Result::err) {
            logw!("media", "{}: what was measured in it does not come along: {e:#}", m0.name)
        }
    }
}
