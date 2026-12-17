//! What a clip shows at a moment, and where a place of the frame lies in the picture that it shows, and back: asked of the renderer itself (its plan, and the numbers that it gives to the shader), so that
//! whoever puts something onto a thing that is seen (a cover onto a face, a window that follows) asks about the pictures that come to the screen and puts it where they have it.
use crate::layer::{Prepared, Setup};
use crate::*;
use pn_model::transition::frame_from;

type P2 = [f64; 2];
/// The way of a pixel into the picture of a layer, as `layer.metal` goes it (`layer_point`, `steady_uv`, `turned_uv`, `around_uv`), with the matrices that it gets.
#[derive(Clone, Debug)]
pub struct Lies {
    /// From shares of the frame to shares of the layer.
    inv: Mat3,
    /// `lens::Model`, and the shape of the layer.
    lens: Option<[f64; 3]>,
    /// Of the source by rows, as a stabiliser and the input sizing have it.
    rows: Vec<Mat3>,
    per: usize,
    /// The columns of the second of two matrices that lie before the rows: a lens and its turns, or everything around.
    turned: Option<[[f64; 3]; 3]>,
}
fn of_columns(m: &M3) -> Mat3 {
    Mat3(std::array::from_fn(|i| m[i % 3][i / 3] as f64))
}
fn on(m: &Mat3, p: P2) -> [f64; 3] {
    m.apply([p[0], p[1], 1.0])
}
fn mixed(a: [f64; 3], b: [f64; 3], k: f64) -> [f64; 3] {
    std::array::from_fn(|i| a[i] + (b[i] - a[i]) * k)
}
/// `lens_ray` and `lens_point` of the shader.
fn ray(p: P2, k: [f64; 4]) -> [f64; 3] {
    let r = p[0].hypot(p[1]);
    if r < 1e-6 {
        return [p[0], p[1], 1.0];
    }
    let mut a = r.min(1.5);
    for _ in 0..6 {
        let t = a * a;
        let d = 1.0 + t * (3.0 * k[0] + t * (5.0 * k[1] + t * (7.0 * k[2] + t * 9.0 * k[3])));
        if d.abs() < 1e-3 {
            break;
        }
        a = (a - (a * (1.0 + t * (k[0] + t * (k[1] + t * (k[2] + t * k[3])))) - r) / d).clamp(0.0, 3.1)
    }
    [p[0] / r * a.sin(), p[1] / r * a.sin(), a.cos()]
}
fn bent(d: [f64; 3], k: [f64; 4]) -> P2 {
    let s = d[0].hypot(d[1]);
    let a = s.atan2(d[2]);
    let t = a * a;
    if s <= 1e-9 {
        return [d[0], d[1]];
    }
    let f = a * (1.0 + t * (k[0] + t * (k[1] + t * (k[2] + t * k[3])))) / s;
    [d[0] * f, d[1] * f]
}
impl Lies {
    /// A layer whose picture has this size; `frame`: which one of its recording it is. None: nothing of it lies in the frame.
    pub(crate) fn of(plan: &Plan, l: &Layer, (sw, sh): (f64, f64), frame: i64) -> Option<Lies> {
        let (w, h) = (plan.opts.w, plan.opts.h);
        let p = Prepared { between: Some((frame, frame, 0.0)), ..Prepared::rgba(fx::dummy2(), false, true, sw, sh) };
        let mut set = Setup::new(w, h);
        if !set.place(plan, l, &p) {
            return None;
        }
        let k2 = f32::from_bits(set.u.strip[2]) as f64;
        let turned = (set.bits & layer::bit::TURNED != 0).then(|| set.steady.get(1)).flatten().map(|m| m.map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]));
        Some(Lies {
            inv: of_columns(&set.u.dst2src).mul(&Mat3::diag(w as f64, h as f64, 1.0)),
            lens: (set.bits & layer::bit::DISTORT != 0).then_some([set.u.ext[1] as f64, k2, set.u.layer_size[2] as f64]),
            rows: if set.bits & layer::bit::STEADY != 0 { set.steady.iter().map(of_columns).collect() } else { vec![] },
            per: (set.u.flags[0] as usize).max(1),
            turned,
        })
    }
    /// The frame is the picture.
    pub fn same() -> Lies {
        Lies { inv: Mat3::ID, lens: None, rows: vec![], per: 1, turned: None }
    }
    /// One matrix says it all.
    pub fn plain(&self) -> bool {
        self.lens.is_none() && self.turned.is_none() && self.per == 1
    }
    /// That matrix, from shares of the frame to shares of the picture (the middle of it, where it is not plain).
    pub fn matrix(&self) -> Mat3 {
        match self.rows.get(self.per / 2).filter(|_| self.turned.is_none()) {
            Some(m) => m.mul(&self.inv),
            None => self.inv,
        }
    }
    /// What of the picture (shares of it, whatever is cropped) is seen at a place of the frame (shares of it). None: it lies behind who looks.
    pub fn source(&self, p: P2) -> Option<P2> {
        let h = on(&self.inv, p);
        if h[2] <= 0.0 {
            return None;
        }
        let mut uv = [h[0] / h[2], h[1] / h[2]];
        if let Some([k1, k2, shape]) = self.lens {
            let d = [uv[0] - 0.5, uv[1] - 0.5];
            let r2 = ((d[0] * shape).powi(2) + d[1] * d[1]) * 4.0 / (1.0 + shape * shape);
            let f = 1.0 / (1.0 - k1 * r2).max(0.02) + k2 * r2 * r2;
            uv = [0.5 + d[0] * f, 0.5 + d[1] * f]
        }
        let q = match (&self.turned, self.rows.is_empty()) {
            (_, true) => uv,
            (Some(l), _) if l[2][2] > 0.0 => self.around(uv, l)?,
            (Some(l), _) => self.turned(uv, l)?,
            (None, _) => self.steady(uv)?,
        };
        q.iter().all(|v| v.is_finite() && v.abs() < 8.0).then_some(q)
    }
    fn steady(&self, uv: P2) -> Option<P2> {
        let q = on(&self.rows[self.per / 2], uv);
        if q[2] <= 0.0 {
            return None;
        }
        let s = [q[0] / q[2], q[1] / q[2]];
        if self.per == 1 {
            return Some(s);
        }
        let r = s[1].clamp(0.0, 1.0) * (self.per - 1) as f64;
        let i = (r as usize).min(self.per - 2);
        let (a, b) = (on(&self.rows[i], uv), on(&self.rows[i + 1], uv));
        let k = r - i as f64;
        Some([a[0] / a[2] * (1.0 - k) + b[0] / b[2] * k, a[1] / a[2] * (1.0 - k) + b[1] / b[2] * k])
    }
    fn turned(&self, uv: P2, l: &[[f64; 3]; 3]) -> Option<P2> {
        let (k, f, bends, across) = ([l[0][0], l[0][1], l[0][2], l[1][0]], [l[1][1], l[1][2]], l[2][0] > 0.0, l[2][1] > 0.0);
        let h = on(&self.rows[0], uv);
        if h[2] <= 0.0 {
            return None;
        }
        let p = [h[0] / h[2], h[1] / h[2]];
        let d = if bends { ray(p, k) } else { [p[0], p[1], 1.0] };
        let rows = &self.rows[2..];
        let seen = |q: [f64; 3]| -> Option<P2> {
            if !bends && q[2] <= 0.0 {
                return None;
            }
            let s = if bends { bent(q, k) } else { [q[0] / q[2], q[1] / q[2]] };
            Some([0.5 + f[0] * s[0], 0.5 + f[1] * s[1]])
        };
        let s = seen(rows[self.per / 2].apply(d))?;
        if self.per == 1 {
            return Some(s);
        }
        let r = s[if across { 0 } else { 1 }].clamp(0.0, 1.0) * (self.per - 1) as f64;
        let i = (r as usize).min(self.per - 2);
        seen(mixed(rows[i].apply(d), rows[i + 1].apply(d), r - i as f64))
    }
    fn around(&self, uv: P2, l: &[[f64; 3]; 3]) -> Option<P2> {
        use std::f64::consts::PI;
        let kind = l[2][2] as u32;
        let d = if kind == 1 {
            let h = on(&self.rows[0], uv);
            [h[0], h[1], 1.0]
        } else {
            let (lon, lat) = ((uv[0] - 0.5) * self.rows[0].0[0], (uv[1] - 0.5) * PI);
            [lon.sin() * lat.cos(), lat.sin(), lon.cos() * lat.cos()]
        };
        let d = self.rows[2].apply(d);
        if kind == 3 {
            return (d[2] > 1e-4).then(|| [0.5 + l[1][1] * d[0] / d[2], 0.5 + l[1][2] * d[1] / d[2]]);
        }
        let s = d[0].hypot(d[1]);
        let f = if l[2][1] > 0.0 {
            let a = s.atan2(d[2]);
            if a > l[2][1] {
                return None;
            }
            let k = if s > 1e-9 { a / l[2][1] / s } else { 0.0 };
            [l[0][1] + d[0] * k * l[0][0], l[1][0] + d[1] * k * l[0][2]]
        } else {
            [(d[0].atan2(d[2]) / (2.0 * PI) + 0.5 - l[0][1]) / l[0][0], (d[1].atan2(d[0].hypot(d[2])) / PI + 0.5 - l[1][0]) / l[0][2]]
        };
        let part = l[2][0] as u32;
        if part == 0 {
            return Some(f);
        }
        if f.iter().any(|v| !(0.0..=1.0).contains(v)) {
            return None;
        }
        Some(if part <= 2 { [f[0] * 0.5 + if part == 2 { 0.5 } else { 0.0 }, f[1]] } else { [f[0], f[1] * 0.5 + if part == 4 { 0.5 } else { 0.0 }] })
    }
    /// From a place near it to the place of the frame that shows `q` of the picture.
    fn near(&self, q: P2, from: P2) -> Option<P2> {
        let off = |p: P2| self.source(p).map(|s| [s[0] - q[0], s[1] - q[1]]);
        let (mut p, mut e) = (from, off(from)?);
        for _ in 0..24 {
            if e[0].hypot(e[1]) < 1e-7 {
                break;
            }
            let d = 1e-4;
            let (x, y) = (off([p[0] + d, p[1]])?, off([p[0], p[1] + d])?);
            let j = [(x[0] - e[0]) / d, (y[0] - e[0]) / d, (x[1] - e[1]) / d, (y[1] - e[1]) / d];
            let det = j[0] * j[3] - j[1] * j[2];
            if det.abs() < 1e-12 {
                break;
            }
            let step = [(j[3] * e[0] - j[1] * e[1]) / det, (j[0] * e[1] - j[2] * e[0]) / det];
            // (no further than it comes closer)
            let next = (0..8).map(|k| 0.5f64.powi(k)).find_map(|k| {
                let n = [p[0] - step[0] * k, p[1] - step[1] * k];
                off(n).filter(|o| o[0].hypot(o[1]) < e[0].hypot(e[1])).map(|o| (n, o))
            });
            let Some(n) = next else { break };
            (p, e) = n
        }
        (e[0].hypot(e[1]) < 1e-4).then_some(p)
    }
    /// Places of the frame and a little around it, and what is seen there.
    fn sown(&self, n: usize) -> impl Iterator<Item = (P2, P2)> + '_ {
        (0..n * n).filter_map(move |k| {
            let p = [(k % n) as f64, (k / n) as f64].map(|v| -0.3 + 1.6 * v / (n - 1) as f64);
            Some((p, self.source(p)?))
        })
    }
    /// Where in the frame (shares of it, also beyond its edges) a place of the picture is seen. None: nowhere.
    pub fn frame(&self, q: P2) -> Option<P2> {
        if self.plain() {
            let h = on(&self.matrix().inverse(), q);
            return (h[2].abs() > 1e-12).then(|| [h[0] / h[2], h[1] / h[2]]).filter(|p| self.source(*p).is_some());
        }
        let far = |x: &(P2, P2)| (x.1[0] - q[0]).hypot(x.1[1] - q[1]);
        let from = self.sown(17).min_by(|a, b| far(a).total_cmp(&far(b)))?.0;
        self.near(q, from)
    }
    /// A lens whose two terms work against each other, or that draws the corners inwards, shows some places of the picture twice.
    fn folds(&self) -> bool {
        let Some([k1, k2, _]) = self.lens else { return false };
        let at = |r: f64| { let r2 = r * r; r * (1.0 / (1.0 - k1 * r2).max(0.02) + k2 * r2 * r2) };
        (0..30).any(|i| at((i + 1) as f64 * 0.05) <= at(i as f64 * 0.05))
    }
    /// The smallest box of the frame (left, top, right, bottom) that has all in it that is seen of a box of the picture. None: nothing of it is.
    pub fn holds(&self, [l, t, r, b]: [f64; 4]) -> Option<[f64; 4]> {
        let mut out = [f64::MAX, f64::MAX, f64::MIN, f64::MIN];
        let mut add = |p: P2| out = [out[0].min(p[0]), out[1].min(p[1]), out[2].max(p[0]), out[3].max(p[1])];
        let n = if self.plain() { 1 } else { 6 };
        let mut lost = self.folds();
        let mut last = if self.plain() { None } else { self.frame([(l + r) * 0.5, (t + b) * 0.5]) };
        for (from, to) in [([l, t], [r, t]), ([r, t], [r, b]), ([r, b], [l, b]), ([l, b], [l, t])] {
            for k in 0..n {
                let k = k as f64 / n as f64;
                let q = [from[0] + (to[0] - from[0]) * k, from[1] + (to[1] - from[1]) * k];
                // (from the one beside it: it is not far)
                match last.filter(|_| !self.plain()).and_then(|p| self.near(q, p)).or_else(|| self.frame(q)) {
                    Some(p) => {
                        add(p);
                        last = Some(p)
                    }
                    None => lost = true,
                }
            }
        }
        if lost {
            // a part of its edge is seen nowhere, or twice: wherever something of it is seen
            const N: usize = 81;
            let step = 1.6 / (N - 1) as f64;
            for (p, q) in self.sown(N).filter(|(_, q)| (l..=r).contains(&q[0]) && (t..=b).contains(&q[1])) {
                add([p[0] - step, p[1] - step]);
                add([p[0] + step, p[1] + step])
            }
        }
        (out[2] >= out[0] && out.iter().all(|v| v.is_finite())).then_some(out)
    }
}

/// What a clip shows at a moment.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Shows {
    /// Its recording at a time, so many frames after the one that is there; and the one that is mixed with it.
    Recording { at: (Time, i32), other: Option<(Time, i32)> },
    /// The timeline inside of it, at this frame of that.
    Timeline(i64),
    /// A picture that is made (a composition, a title, a generator), or that of what is below.
    Made,
}
/// A clip at a moment of its timeline, as it is drawn there.
pub struct Moment {
    pub t: Time,
    /// Of its keyframes.
    pub key: Time,
    pub shows: Shows,
    plan: Plan,
    layer: Layer,
}
impl Moment {
    /// Where its picture lies in the frame in which windows of its own grade lie. `frame`: which of its recording it is. None: nothing of it is seen.
    pub fn lies(&self, frame: i64) -> Option<Lies> {
        match &self.layer.content {
            // (its grade is made inside, where the recording is)
            Content::Nested(n) if n.over.is_some() => Some(Lies::same()),
            Content::Nested(n) => Lies::of(&self.plan, &self.layer, (n.seq.width as f64, n.seq.height as f64), frame),
            Content::Frame { .. } => {
                let v = self.layer.media.as_ref().and_then(|m| m.info.video.get(self.layer.clip.stream as usize).or(m.info.video.first()))?;
                Lies::of(&self.plan, &self.layer, (v.width.max(1) as f64, v.height.max(1) as f64), frame)
            }
            _ => Lies::of(&self.plan, &self.layer, (self.plan.seq.width as f64, self.plan.seq.height as f64), frame),
        }
    }
}
/// A clip of a timeline by itself: whatever else is seen there, and whether it is on, muted or faded out at the moment.
pub struct Alone {
    p: ProjectRef,
    seq: SequenceRef,
    track: usize,
    id: Id,
    /// The frames of the timeline in which it is seen, with the transitions at both of its ends.
    pub frames: std::ops::RangeInclusive<i64>,
}
impl Alone {
    /// None: there is no such clip with a picture.
    pub fn of(p: &ProjectRef, seq: &SequenceRef, id: Id) -> Option<Alone> {
        let (track, i) = seq.video.iter().enumerate().find_map(|(k, t)| Some((k, t.index_of(id)?)))?;
        let sc = schemas::clip_video();
        let mut s = Sequence::clone(seq);
        s.fx.clear();
        s.subs.clear();
        for (k, t) in s.video.iter_mut().enumerate() {
            let t = Arc::make_mut(t);
            (t.muted, t.solo) = (k != track, false);
            t.fx.clear();
            if k == track {
                let c = Arc::make_mut(&mut t.clips[i]);
                (c.enabled, c.fade_in, c.fade_out) = (true, Time::ZERO, Time::ZERO);
                // (a grade may stand in place of that of the recording, inside: where its windows lie is asked as if there were one)
                if c.kind == ClipKind::Multicam {
                    (c.grade, c.grade_off) = (Some(c.grade.clone().unwrap_or_default()), false)
                }
                c.video.reset("opacity");
                c.video.set_f(sc, "opacity", 100.0).ok()?
            }
        }
        let (t, r) = (&s.video[track], s.rate);
        let c = &t.clips[i];
        let on = |h: Option<&Transition>| h.filter(|h| !h.off && h.dur.0 > 0).map(|h| (h.dur.mul_f64(h.align as f64), h.dur));
        let before = t.adjacent_prev(i).and_then(|_| on(c.head.as_ref())).map_or(Time::ZERO, |h| h.0);
        let after = t.adjacent_next(i).and_then(|n| on(n.head.as_ref())).map_or(Time::ZERO, |h| h.1 - h.0);
        let last = if c.dur.0 > 0 { c.end() + after - Time(1) } else { c.start };
        let frames = r.to_frame(frame_from(r, c.start - before).min(c.start))..=r.to_frame(last);
        Some(Alone { p: p.clone(), seq: Arc::new(s), track, id, frames })
    }
    /// The clip at a frame of the timeline, and after it the other moments that it shows there (echoes), as far as they lie beyond those frames.
    pub fn at(&self, frame: i64) -> Vec<Moment> {
        let o = RenderOpts { bypass_grades: true, bypass_comps: true, ..RenderOpts::new(self.seq.width.max(1), self.seq.height.max(1)) };
        let t = self.seq.rate.from_frame(frame);
        let mut plan = Plan::build(&self.p, &self.seq, t, &o);
        let mut own = None;
        for i in std::mem::take(&mut plan.items) {
            match i {
                Item::Layer(l) if l.clip.id == self.id => own = Some(l),
                Item::Transition { a, b, .. } => own = a.into_iter().chain(b).find(|l| l.clip.id == self.id).or(own),
                _ => {}
            }
        }
        if own.is_none() {
            // (nothing of it is to be seen: what it would show)
            let tr = self.seq.video[self.track].clone();
            let c = tr.clips.iter().find(|c| c.id == self.id).cloned();
            own = c.filter(|c| c.contains(t.max(c.start))).and_then(|c| plan.layer_at(&tr, &c, t.max(c.start), 0, true, None))
        }
        let Some(mut l) = own else { return vec![] };
        let echoes = std::mem::take(&mut l.echoes);
        let r = self.seq.rate;
        let beyond = echoes.into_iter().map(|e| Layer::clone(&e.1)).filter(|e| !self.frames.contains(&r.to_frame_round(e.seq_t)));
        std::iter::once(l).chain(beyond.collect::<Vec<_>>()).map(|l| self.moment(&plan, l)).collect()
    }
    /// Recordings that compositions on it bring into its picture (a graphic on a surface, a sky), in the middle of it.
    pub fn others(&self) -> Vec<Id> {
        let Some(c) = self.seq.video[self.track].clips.iter().find(|c| c.id == self.id) else { return vec![] };
        if !c.fx.iter().any(|f| f.enabled && f.composed()) {
            return vec![];
        }
        let o = RenderOpts { bypass_grades: true, ..RenderOpts::new(self.seq.width.max(1), self.seq.height.max(1)) };
        let mut v = vec![];
        Plan::build(&self.p, &self.seq, self.seq.rate.snap_down(c.start + c.dur.mul_f64(0.5)), &o).visit(&mut |_, l| v.extend(l.media.as_ref().map(|m| m.id).filter(|m| *m != c.media)));
        v.sort();
        v.dedup();
        v
    }
    fn moment(&self, plan: &Plan, layer: Layer) -> Moment {
        let at = |n: usize| plan.needs.get(n).map_or((Time::ZERO, 0), |n| (n.t, n.step));
        let shows = match &layer.content {
            Content::Frame { need, blend } => Shows::Recording { at: at(*need), other: blend.filter(|b| b.1 >= 0.01).map(|b| at(b.0)) },
            Content::Nested(n) => Shows::Timeline(n.seq.rate.to_frame_round(n.t)),
            _ => Shows::Made,
        };
        Moment { t: layer.seq_t, key: layer.local_t, shows, plan: Plan { needs: vec![], wishes: vec![], items: vec![], pair: None, ..plan.clone() }, layer }
    }
}
