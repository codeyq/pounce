//! What a clip that shows a timeline has to show: where nothing of it is, it is black (or silent).
use crate::model::*;
use pn_base::*;

type Span = (Time, Time);
/// Brings spans together, in order.
fn joined(mut v: Vec<Span>) -> Vec<Span> {
    v.sort();
    let mut out: Vec<Span> = vec![];
    for (a, b) in v.into_iter().filter(|(a, b)| a < b) {
        match out.last_mut() {
            Some(l) if a <= l.1 => l.1 = l.1.max(b),
            _ => out.push((a, b)),
        }
    }
    out
}
/// A clip of which no picture can be seen, at no time: without opacity, without a size, cropped away, or wholly outside of the frame. What moves, what
/// is turned in space and what has effects is taken to be seen.
fn unseen(p: &Project, s: &Sequence, c: &Clip) -> bool {
    let d = crate::schemas::clip_video();
    let v = |id: &str| c.video.value(d, id, Time::ZERO);
    let still = |ids: &[&str]| ids.iter().all(|i| !c.video.animated(i));
    if still(&["opacity"]) && v("opacity")[0] <= 0.0 || still(&["zoom"]) && (v("zoom")[0] == 0.0 || v("zoom")[1] == 0.0) {
        return true;
    }
    if !c.fx.is_empty() || !still(&["position", "zoom", "anchor", "pitch", "yaw", "crop", "fit"]) || c.stabilization.is_some() || v("pitch")[0] != 0.0 || v("yaw")[0] != 0.0 || v("distort")[0] != 0.0 {
        return false;
    }
    let (sw, sh) = (s.width.max(1) as f32, s.height.max(1) as f32);
    let size = match c.kind {
        ClipKind::Media => p.media.get(&c.media).and_then(|m| m.info.video.get(c.stream as usize).or(m.info.video.first())).map(|v| (v.width.max(1) as f32, v.height.max(1) as f32)),
        _ if c.is_nested() => p.seq(c.sequence).map(|q| (q.width.max(1) as f32, q.height.max(1) as f32)),
        _ => None,
    };
    let (w, h) = size.unwrap_or((sw, sh));
    let crop = v("crop");
    if crop[0] + crop[1] >= w.max(sw) || crop[2] + crop[3] >= h.max(sh) {
        return true;
    }
    // no larger than this, whatever the scaling; turned by any angle it stays within its circle
    let k = (sw / w).max(sh / h).max(1.0);
    let (z, a, at) = (v("zoom"), v("anchor"), v("position"));
    let zoom = z[0].abs().max(z[1].abs());
    let r = (w * k).hypot(h * k).max(sw.hypot(sh)) * 0.5 * zoom + a[0].hypot(a[1]) * (zoom + 1.0);
    at[0].abs() - r >= sw * 0.5 || at[1].abs() - r >= sh * 0.5
}
/// Where something of the timeline is in [a, b): on its tracks of sound, or on the others. `angle`: the one track that a multicam clip shows.
fn filled(p: &Project, s: &Sequence, sound: bool, angle: Option<u32>, (a, b): Span, depth: usize) -> Vec<Span> {
    let list = if sound { &s.audio } else { &s.video };
    let one = angle.map(|x| x as usize).filter(|x| *x < list.len());
    let solo = list.iter().any(|t| t.solo);
    let mut out = vec![];
    for (_, t) in list.iter().enumerate().filter(|(i, t)| one.map_or(!t.muted && (!solo || t.solo), |x| x == *i)) {
        for c in t.clips[t.lower_bound(a)..].iter().take_while(|c| c.start < b).filter(|c| c.enabled && (sound || !unseen(p, s, c))) {
            out.extend(shown(p, c, sound, (c.start.max(a), c.end().min(b)), depth));
        }
    }
    joined(out)
}
/// Where a clip has something to show in [a, b) of its timeline.
fn shown(p: &Project, c: &Clip, sound: bool, (a, b): Span, depth: usize) -> Vec<Span> {
    if !c.is_nested() || depth >= MAX_NESTING {
        return vec![(a, b)];
    }
    let Some(q) = p.seq(c.sequence) else { return vec![] };
    let angle = (c.kind == ClipKind::Multicam).then_some(c.angle);
    if c.freeze || c.remap.len() > 1 {
        let (x, y) = c.source_range();
        let any = !filled(p, q, sound, angle, (x, y.max(x + Time(1))), depth + 1).is_empty();
        return if any { vec![(a, b)] } else { vec![] };
    }
    let k = c.speed.abs().max(1e-9);
    let into = |t: Time| c.src_in + if c.reverse { c.end() - t } else { t - c.start }.mul_f64(k);
    let back = |t: Time| {
        let d = (t - c.src_in).mul_f64(1.0 / k);
        (if c.reverse { c.end() - d } else { c.start + d }).max(a).min(b)
    };
    let (x, y) = (into(a).min(into(b)), into(a).max(into(b)));
    filled(p, q, sound, angle, (x, y), depth + 1).into_iter().map(|(u, v)| if c.reverse { (back(v), back(u)) } else { (back(u), back(v)) }).collect()
}
/// Parts of a clip on a picture track, as `empty`, where nothing else of its timeline is seen either: what lies over a picture is not black, and what is
/// hidden by a solo is not seen at all.
pub fn black(p: &Project, s: &Sequence, c: &Clip, rate: FrameRate) -> Vec<Span> {
    let solo = s.video.iter().any(|t| t.solo);
    let seen: Vec<&TrackRef> = s.video.iter().filter(|t| !t.muted && (!solo || t.solo)).collect();
    if !seen.iter().any(|t| t.index_of(c.id).is_some()) {
        return vec![];
    }
    let (a, b) = (c.start, c.end());
    let others = seen.iter().flat_map(|t| t.clips[t.lower_bound(a)..].iter().take_while(|x| x.start < b)).filter(|x| x.id != c.id && x.enabled && !unseen(p, s, x));
    let cover = joined(others.flat_map(|x| shown(p, x, false, (x.start.max(a), x.end().min(b)), 0)).collect());
    let half = rate.frame_dur() / 2;
    let mut out = vec![];
    for (x, y) in empty(p, c, false, rate) {
        let mut at = x;
        for (u, v) in cover.iter().copied().filter(|(u, v)| *v > x && *u < y).chain([(y, y)]) {
            if u - at > half {
                out.push((at, u.min(y)))
            }
            at = at.max(v)
        }
    }
    out
}
/// Parts of a clip that shows a timeline, in the time of the timeline it lies on, where that one has nothing: whole frames of `rate`, rounding apart.
pub fn empty(p: &Project, c: &Clip, sound: bool, rate: FrameRate) -> Vec<Span> {
    let (a, b) = (c.start, c.end());
    let half = rate.frame_dur() / 2;
    let (mut at, mut out) = (a, vec![]);
    for (x, y) in joined(shown(p, c, sound, (a, b), 0)).into_iter().chain([(b, b)]) {
        if x - at > half {
            out.push((at, x))
        }
        at = at.max(y)
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    fn f(n: i64) -> Time {
        FrameRate::new(25, 1).from_frame(n)
    }
    fn clip(p: &mut Project, at: i64, len: i64) -> Clip {
        Clip { id: p.new_id(), kind: ClipKind::Generator, start: f(at), dur: f(len), ..Default::default() }
    }
    fn timeline(p: &mut Project, clips: Vec<Clip>) -> Id {
        let id = p.new_id();
        let t = Track { id, clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() };
        p.add_sequence(Sequence { rate: FrameRate::new(25, 1), video: vec![Arc::new(t)], ..Default::default() })
    }
    fn gaps(p: &Project, c: &Clip) -> Vec<(i64, i64)> {
        let r = FrameRate::new(25, 1);
        empty(p, c, false, r).into_iter().map(|(a, b)| (r.to_frame_round(a), r.to_frame_round(b))).collect()
    }
    #[test]
    fn gaps_of_what_is_inside() {
        let mut p = Project::default();
        // [0..50) [60..100)
        let v = vec![clip(&mut p, 0, 50), clip(&mut p, 60, 40)];
        let inner = timeline(&mut p, v);
        let c = Clip { kind: ClipKind::Compound, sequence: inner, start: f(1000), dur: f(100), ..Default::default() };
        assert_eq!(gaps(&p, &c), [(1050, 1060)]);
        // the part it shows, longer than it is, faster, backwards, one picture of it
        assert_eq!(gaps(&p, &Clip { src_in: f(55), dur: f(45), ..c.clone() }), [(1000, 1005)]);
        assert_eq!(gaps(&p, &Clip { dur: f(120), ..c.clone() }), [(1050, 1060), (1100, 1120)]);
        assert_eq!(gaps(&p, &Clip { speed: 2.0, dur: f(50), ..c.clone() }), [(1025, 1030)]);
        assert_eq!(gaps(&p, &Clip { reverse: true, ..c.clone() }), [(1040, 1050)]);
        assert_eq!(gaps(&p, &Clip { freeze: true, src_in: f(55), ..c.clone() }), [(1000, 1100)]);
        assert_eq!(gaps(&p, &Clip { freeze: true, src_in: f(20), ..c.clone() }), []);
        // one level deeper; and one that is gone
        let deep = timeline(&mut p, vec![Clip { id: 900, ..Clip { start: f(0), ..c.clone() } }]);
        assert_eq!(gaps(&p, &Clip { sequence: deep, ..c.clone() }), [(1050, 1060)]);
        assert_eq!(gaps(&p, &Clip { sequence: 4242, ..c.clone() }), [(1000, 1100)]);
        // a part of something that runs backwards: [40..50) of it is the gap
        let back = timeline(&mut p, vec![Clip { id: 901, start: f(0), reverse: true, ..c.clone() }]);
        assert_eq!(gaps(&p, &Clip { sequence: back, src_in: f(35), dur: f(20), ..c.clone() }), [(1005, 1015)]);
        // off, hidden, sound
        assert_eq!(empty(&p, &c, true, FrameRate::new(25, 1)).len(), 1);
        let t = p.seq(inner).unwrap().video[0].id;
        p.track_mut(inner, t).unwrap().muted = true;
        assert_eq!(gaps(&p, &c), [(1000, 1100)]);
        p.track_mut(inner, t).unwrap().muted = false;
        let first = p.seq(inner).unwrap().video[0].clips[0].id;
        p.clip_mut(inner, first).unwrap().enabled = false;
        assert_eq!(gaps(&p, &c), [(1000, 1060)]);
        // what shows no timeline is whole
        assert_eq!(gaps(&p, &Clip { kind: ClipKind::Title, sequence: 0, ..c }), []);
    }
}
