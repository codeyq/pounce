//! A photo that is turned on its side takes along what lies on it: its crop in every album, what was repaired, what was painted, and the gradients and ellipses of its masks.
//! Those of a set are at the same place of each of its photos: they go along when all of them are turned.
use super::*;
use pn_vision::{heal, mask as vm};
use std::collections::HashMap;
use std::sync::Arc;

/// How a file was turned: quarters clockwise, and its width over its height before that.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Turn {
    quarters: u16,
    shape: f32,
}
impl Turn {
    fn of(p: &Project, was: &MediaItem) -> Option<Turn> {
        let now = p.media.get(&was.id)?;
        let quarters = (now.decode.turn / 90 + 4 - was.decode.turn / 90 % 4) % 4;
        let v = was.info.video.first()?;
        (quarters != 0 && was.info.is_still()).then_some(Turn { quarters, shape: v.width.max(1) as f32 / v.height.max(1) as f32 })
    }
    fn side(&self) -> bool {
        self.quarters % 2 == 1
    }
}
/// Files that were turned (`was`: as they were before) take along what lies on them. Returns where they lie in albums (album, clip).
pub(in crate::tools) fn went(p: &mut Project, was: &[Arc<MediaItem>]) -> Result<Vec<(Id, Id)>> {
    let turns: HashMap<Id, Turn> = was.iter().filter_map(|m| Some((m.id, Turn::of(p, m)?))).collect();
    if turns.is_empty() {
        return Ok(vec![]);
    }
    let mine: Vec<(SequenceRef, ClipRef)> = p.sequences.values().flat_map(|s| s.video.iter().flat_map(|t| &t.clips).filter(|c| c.kind == ClipKind::Media && turns.contains_key(&c.media)).map(|c| (s.clone(), c.clone()))).collect();
    let mut out = vec![];
    let found: Vec<Vec<Outline>> = mine.iter().map(|x| outlines(p, x)).collect();
    for (s, c) in &mine {
        let t = &turns[&c.media];
        if s.album {
            out.push((s.id, c.id));
            let old = was.iter().find(|m| m.id == c.media).context("media")?;
            let now = p.media.get(&c.media).cloned().context("media")?;
            let l = Lies::of(s, c, old);
            let mut r = l.turned(t.quarters);
            if l.tilt != [0.0; 2] {
                let x = p.clip_mut(s.id, c.id)?;
                let k = l.scale.0 / Lies::of(s, x, &now).scale.0;
                for (id, v) in ["rotation", "pitch", "yaw"].into_iter().zip(tilted(&l, t.quarters, k)) {
                    x.video.set_f(schemas::clip_video(), id, v as f32)?
                }
                let new = Lies::of(s, x, &now);
                if !new.holds(r, new.turn) {
                    r = new.largest(r[2] * new.size.0 / (r[3] * new.size.1), new.turn, (r[0] + r[2] * 0.5, r[1] + r[3] * 0.5))
                }
            }
            if l.crop != r {
                Lies::of(s, p.seq(s.id).and_then(|q| q.clip(c.id)).context("photo")?, &now).set_crop(p.clip_mut(s.id, c.id)?, r)?
            }
        }
        things(p.clip_mut(s.id, c.id)?, t)?
    }
    let sets: std::collections::HashSet<Id> = mine.iter().map(|x| x.1.group).filter(|g| *g != 0).collect();
    for set in sets {
        let all: Vec<Option<Turn>> = albums(p).flat_map(|s| of_album(p, s)).filter(|c| c.group == set).map(|c| turns.get(&c.media).copied()).collect();
        let one = all.first().copied().flatten().filter(|t| all.iter().all(|x| x.is_some_and(|x| x.quarters == t.quarters)));
        let Some(g) = p.groups.iter_mut().find(|g| g.id == set) else { continue };
        g.graphs_mut().for_each(|g| graph(g, &|w| {
            turns.iter().for_each(|(m, t)| strokes(w, t, *m));
            if let Some(t) = &one { lies(w, t) }
        }))
    }
    // what was found in it is where it was
    for (x, old) in mine.iter().zip(found) {
        let (Some(was), Some(now)) = (was.iter().find(|m| m.id == x.1.media), p.media.get(&x.1.media)) else { continue };
        for (o, n) in old.iter().zip(outlines(p, x)) {
            let (o, n) = (vm::piece(o, 0), vm::piece(&n, 0));
            let (from, to) = (vm::file(was.pictured(), x.1.stream, &o), vm::file(now.pictured(), x.1.stream, &n));
            // (one that cannot be read is found again; a sky that lay on its side was not found there)
            let some = |m: &MediaItem, f: &std::path::Path| vm::MaskTrack::load(f, m.pictured()).ok().filter(|t| t.get(0).is_some_and(|m| m.area() > 0.0));
            if let Some(t) = some(was, &from).filter(|_| some(now, &to).is_none()) {
                let _ = t.turned(now.pictured(), turns[&was.id].quarters).keep(&n);
            }
        }
    }
    Ok(out)
}
/// What masks of a photo, and of its set, look for.
fn outlines(p: &Project, (s, c): &(SequenceRef, ClipRef)) -> Vec<Outline> {
    let c = p.seq(s.id).and_then(|s| s.clip(c.id)).unwrap_or(c);
    let set = p.groups.iter().find(|g| c.group != 0 && g.id == c.group);
    c.grade.iter().chain(set.into_iter().flat_map(|g| g.pre.iter().chain(&g.post))).flat_map(|g| &g.nodes).flat_map(|n| &n.windows).filter_map(|w| Some(w.outline.as_ref()?.in_photo(c.media)?.into_owned())).collect()
}
/// How a photo that is turned in space lies after it was turned on its side: what stood upright in it is level now. `k`: how much smaller it is in its frame, whose camera
/// stays where it is. Angle, pitch and yaw in degrees.
fn tilted(l: &Lies, quarters: u16, k: f64) -> [f64; 3] {
    // (mirrored one way it turns the other way round)
    let a = 90.0 * if l.flip.0 != l.flip.1 { 4 - quarters % 4 } else { quarters % 4 } as f64;
    let z = |d: f64| { let (s, c) = d.to_radians().sin_cos(); pn_color::Mat3([c, -s, 0.0, s, c, 0.0, 0.0, 0.0, 1.0]) };
    let x = { let (s, c) = l.tilt[0].to_radians().sin_cos(); pn_color::Mat3([1.0, 0.0, 0.0, 0.0, c, -s, 0.0, s, c]) };
    let y = { let (s, c) = l.tilt[1].to_radians().sin_cos(); pn_color::Mat3([c, 0.0, s, 0.0, 1.0, 0.0, -s, 0.0, c]) };
    let m = z(a).mul(&y).mul(&x).mul(&z(l.turn)).mul(&z(-a)).0;
    let more = |v: f64| (v.sin() * k).clamp(-0.7, 0.7).asin().to_degrees();
    [m[3].atan2(m[4]).to_degrees(), more((-m[5]).asin()), more(m[2].atan2(m[8]))]
}
fn graph(g: &mut Arc<Grade>, f: &dyn Fn(&mut Window)) {
    if g.nodes.iter().flat_map(|n| &n.windows).any(|w| w.on_picture > 0.0 || !w.paint.is_empty() || w.outline.is_some()) {
        Arc::make_mut(g).nodes.iter_mut().flat_map(|n| &mut n.windows).for_each(f)
    }
}
/// What lies on a photo alone.
fn things(c: &mut Clip, t: &Turn) -> Result<()> {
    let media = c.media;
    for g in c.grade.iter_mut().chain(&mut c.versions) {
        graph(g, &|w| {
            strokes(w, t, media);
            lies(w, t)
        })
    }
    let s = schemas::video_fx(repair::KIND).context("no effect retouch")?;
    for f in c.fx.iter_mut().filter(|f| f.kind == repair::KIND) {
        let v: Vec<heal::Spot> = heal::spots(f.params.text("spots")).iter().map(|s| s.turned(t.quarters, t.shape)).collect();
        f.params.set_json(s, "spots", &json!(serde_json::to_string(&v)?), None)?
    }
    Ok(())
}
/// What was painted in the picture of a photo, and where somebody is in it.
fn strokes(w: &mut Window, t: &Turn, media: Id) {
    for x in w.outline.iter_mut().flat_map(|o| &mut o.who).filter(|x| x.0 == media) {
        x.1 = heal::turned(x.1, t.quarters)
    }
    for s in w.paint.iter_mut().filter(|s| s.media == media) {
        let s = Arc::make_mut(s);
        s.points.iter_mut().chain(&mut s.pressed_at).for_each(|q| *q = heal::turned(*q, t.quarters));
        if t.side() {
            s.radius /= t.shape
        }
        if !s.kept.is_empty() {
            s.kept = pn_vision::mask::kept_turned(&s.kept, t.quarters)
        }
    }
}
/// Where a window lies on the picture.
fn lies(w: &mut Window, t: &Turn) {
    let sc = schemas::window();
    if let Some(o) = &mut w.outline {
        o.at = o.at.map(|q| heal::turned(q, t.quarters))
    }
    if w.on_picture <= 0.0 {
        return;
    }
    let (k, side) = (w.on_picture, t.side());
    let mut to = |id: &str, f: &dyn Fn([f32; 4]) -> [f32; 4]| drop(w.params.map_values(sc, id, Time::ZERO, &|_, v| f(v)));
    to("center", &|v| { let q = heal::turned([v[0], v[1]], t.quarters); [q[0], q[1], v[2], v[3]] });
    to("rotation", &|v| { let a = v[0] + 90.0 * t.quarters as f32; [if a > 180.0 { a - 360.0 } else { a }, v[1], v[2], v[3]] });
    if side {
        to("size", &|v| [v[0] * k, v[1] / k, v[2], v[3]]);
        // (of these in heights of the picture, of the others in shares of their size)
        if matches!(w.kind, WindowType::Polygon | WindowType::Bezier | WindowType::Gradient) {
            w.params.map_values(sc, "softness", Time::ZERO, &|_, v| v.map(|x| x / k));
        }
        w.on_picture = 1.0 / k
    }
    for q in w.points.iter_mut().chain(w.shapes.iter_mut().flatten()) {
        *q = heal::turned(*q, t.quarters)
    }
}
