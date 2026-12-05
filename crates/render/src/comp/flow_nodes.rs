//! Nodes of optical flow (comp-flow; a part of `build`): the frames they look at, and the values they make of them (`comp::flow`).
use super::*;
use crate::comp::flow::{Job, What};
use pn_model::comp_flow::frame_list;
use pn_model::comp_kinds::Kind;
use pn_model::{FlowQuality, FlowRange};

/// So many frames at most lies a frame that is repaired from a good one.
const MOST: i64 = 8;
/// So many steps at most has the chain of a vector warp from now to its reference frame: one frame each, or as many as it takes beyond.
const STEPS: i64 = 32;

/// What there is on one side of a frame that is repaired.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) enum Side {
    /// A good frame, so many frames away.
    Good(i64),
    /// None: the recording ends, or begins, with the damaged one.
    End,
    /// None as near as frames are looked for.
    Far,
}

impl<'a> Build<'a, '_> {
    /// The frame of the composition a moment is (frames of the timeline, as fast as the clip is played).
    fn frame_of(&self, t: Time) -> i64 {
        (t.0 as f64 / self.step.0.max(1) as f64).round() as i64
    }
    fn frames_on(&self, t: Time, k: f64) -> Time {
        t + self.step.mul_f64(k)
    }
    /// The moment of the reference frame of a vector warp.
    fn reference(&self, x: &P) -> Time {
        self.step.mul_f64(x.f("frame") as f64)
    }
    /// The moments of the plate that a vector warp chains its motion through, from now to the reference (both of them too).
    fn chain(&self, t: Time, r: Time) -> Vec<Time> {
        let d = self.frame_of(r) - self.frame_of(t);
        let step = (d.abs() + STEPS - 1) / STEPS;
        let mut v: Vec<Time> = (0..d.abs()).step_by(step.max(1) as usize).map(|k| self.frames_on(t, (k * d.signum()) as f64)).collect();
        v.push(r);
        v
    }
    /// The frame of every recording and timeline that what comes into a port shows at a moment.
    fn frames_in(&mut self, root: Key) -> Vec<((usize, Id), i64)> {
        let (mut out, mut seen, mut stack) = (vec![], HashSet::new(), vec![root]);
        while let Some(k) = stack.pop() {
            if seen.len() > 1000 || !seen.insert(k) {
                continue;
            }
            let Some(n) = self.node(&k) else { continue };
            if let Some(kind) = n.info().filter(|_| n.enabled) {
                let set = self.params(n, k.2).into_owned();
                let p = P::new(kind.schema, &set, k.2);
                let frame = match n.kind.as_str() {
                    "media" => self.plan.project.media.get(&n.media).filter(|m| !m.info.is_still()).and_then(|m| {
                        let v = m.info.video.get(n.stream as usize).or(m.info.video.first())?;
                        Some(load_time(n, &p, k.2, media_end(m, n.stream)).map(|t| v.rate.to_frame(t)))
                    }),
                    "timeline" => self.plan.project.seq(n.sequence).map(|s| load_time(n, &p, k.2, Some(s.duration()).filter(|d| d.0 > 0)).map(|t| s.rate.to_frame(t))),
                    "input" if self.scopes[k.0].parent.is_none() && self.of.fx.is_some() && !self.of.sides => Some(self.input_frame(k.2)),
                    _ => None,
                };
                // (a picture that is not there is one too: nothing)
                out.extend(frame.map(|f| ((k.0, k.1), f.unwrap_or(i64::MIN))))
            }
            let more = self.needs(&k, n);
            stack.extend(more)
        }
        out.sort_unstable();
        out
    }
    /// What there is on both sides of a frame that is repaired. A frame of a recording that is shown where frames are damaged is good nowhere: beyond its ends a recording shows
    /// its first or its last frame, and one of fewer frames a second shows each more than once. None: the frame is good.
    fn repaired(&mut self, k: &Key, n: &CompNode, text: &str) -> Option<[Side; 2]> {
        if let Some(r) = self.repairs.get(k) {
            return *r;
        }
        let frame = self.frame_of(k.2);
        let runs = frame_list(text).ok()?;
        let listed = |f: i64| f == frame || runs.iter().any(|r| (r.0..=r.1).contains(&f));
        let damaged = runs.is_empty() || runs.iter().any(|r| (r.0..=r.1).contains(&frame));
        let at = |b: &mut Self, f: i64| b.frames_in((k.0, n.input(0), b.frames_on(k.2, (f - frame) as f64)));
        let r = (damaged && n.input(0) != 0).then(|| {
            let around: Vec<Vec<((usize, Id), i64)>> = (-MOST..=MOST).map(|d| at(self, frame + d)).collect();
            // the recording that is damaged is one that runs: not a logo, nor an element that has ended, or is about to
            let mut frames: HashMap<(usize, Id), HashSet<i64>> = HashMap::new();
            around.iter().flatten().for_each(|x| _ = frames.entry(x.0).or_default().insert(x.1));
            let most = frames.values().map(HashSet::len).max().unwrap_or(0);
            let runs = |x: &((usize, Id), i64)| frames[&x.0].len() > 1 && frames[&x.0].len() * 2 >= most;
            let shows = |d: i64| around[(d + MOST) as usize].iter().filter(|x| runs(x)).copied();
            let mut bad: HashSet<((usize, Id), i64)> = shows(0).collect();
            [-1, 1].map(|dir| {
                let mut far = true;
                for d in 1..=MOST {
                    if listed(frame + d * dir) {
                        bad.extend(shows(d * dir));
                        continue;
                    }
                    far = false;
                    if !shows(d * dir).any(|x| bad.contains(&x)) {
                        return Side::Good(d);
                    }
                }
                if far { Side::Far } else { Side::End }
            })
        });
        self.repairs.insert(*k, r);
        r
    }
    /// What a node that repairs frames reads.
    pub(super) fn repair_asked(&mut self, k: &Key, n: &CompNode, text: &str) -> Vec<(usize, Time)> {
        let mut v = vec![(0, k.2)];
        if let Some(s) = self.repaired(k, n, text).filter(|s| !s.contains(&Side::Far)) {
            for (side, dir) in s.iter().zip([-1.0, 1.0]) {
                if let Side::Good(d) = side {
                    v.push((0, self.frames_on(k.2, *d as f64 * dir)))
                }
            }
        }
        v
    }
    /// The ports and times a node of optical flow reads; None: it is none.
    pub(super) fn flow_asked(&self, n: &CompNode, x: &P, t: Time) -> Option<Vec<(usize, Time)>> {
        let on = |k: f64| self.frames_on(t, k);
        let mut v = match n.kind.as_str() {
            "flow.vectors" => vec![(0, t), (0, on(if x.i("to") == 1 { -1.0 } else { 1.0 }))],
            "flow.tween" if n.input(1) != 0 => vec![(0, t), (1, t)],
            "flow.tween" => vec![(0, t), (0, on(1.0))],
            "flow.smooth" | "flow.denoise" => {
                let f = x.i("frames").clamp(1, 4);
                let mut v = vec![(0, t)];
                v.extend((1..=f).flat_map(|k| [(0, on(-k as f64)), (0, on(k as f64))]));
                v
            }
            "flow.warp" => {
                let r = self.reference(x);
                let mut v = vec![(0, r)];
                v.extend(self.chain(t, r).into_iter().map(|m| (1, m)));
                v
            }
            _ => return None,
        };
        // the mask is of now
        if let Some(m) = n.info().and_then(|k| k.mask_port()) {
            v.push((m, t))
        }
        Some(v)
    }
    fn port_at(&mut self, k: &Key, n: &CompNode, port: usize, t: Time) -> Vid {
        match self.memo.get(&(k.0, n.input(port), t)) {
            Some(v) if n.input(port) != 0 => *v,
            _ => self.empty(),
        }
    }
    pub(super) fn flows(&mut self, k: &Key, n: &'a CompNode, kind: &Kind, p: &P, mask: Option<Vid>) -> Option<Vid> {
        if !kind.id.starts_with("flow.") {
            return None;
        }
        let t = k.2;
        let range = [FlowRange::Small, FlowRange::Medium, FlowRange::Large][p.i("range").clamp(0, 2) as usize];
        let quality = [FlowQuality::Faster, FlowQuality::Better, FlowQuality::Best][p.i("quality").clamp(0, 2) as usize];
        let push = |b: &mut Self, what: What, ins: &[Vid]| -> Vid {
            // (what lies outside of the frame is not looked at)
            let frame = b.frame;
            b.ir.push(Op::Flow(Arc::new(Job { what, range, quality })), ins, &[], false, frame)
        };
        let now = self.port_at(k, n, 0, t);
        let empty = |b: &Self, v: Vid| matches!(b.ir.vals[v].op, Op::Empty);
        Some(match kind.id {
            "flow.vectors" => {
                let other = self.port_at(k, n, 0, self.frames_on(t, if p.i("to") == 1 { -1.0 } else { 1.0 }));
                let scale = if p.i("unit") == 1 { [(1.0 / self.w) as f32, (1.0 / self.h) as f32] } else { [(1.0 / self.px) as f32; 2] };
                push(self, What::Vectors { scale }, &[now, other])
            }
            "flow.tween" => {
                let b = if n.input(1) != 0 { self.port_at(k, n, 1, t) } else { self.port_at(k, n, 0, self.frames_on(t, 1.0)) };
                let at = p.f("at").clamp(0.0, 1.0);
                if at <= 0.0 || empty(self, b) {
                    now
                } else if at >= 1.0 || empty(self, now) {
                    b
                } else {
                    push(self, What::Tween { at }, &[now, b])
                }
            }
            "flow.repair" => {
                if let Err(e) = frame_list(p.text("frames")) {
                    self.warn(format!("{}: {e}; the picture is handed on", n.title()));
                    return Some(now);
                }
                let frame = self.frame_of(t);
                let side = |b: &mut Self, d: i64| b.port_at(k, n, 0, b.frames_on(t, d as f64));
                match self.repaired(k, n, p.text("frames")) {
                    None => now,
                    Some([Side::Good(a), Side::Good(b)]) => {
                        let (before, behind) = (side(self, -a), side(self, b));
                        push(self, What::Tween { at: a as f32 / (a + b) as f32 }, &[before, behind])
                    }
                    // (the recording begins or ends with it: there is one good frame beside it)
                    Some([Side::Good(a), Side::End]) => {
                        self.warn(format!("{}: there is no good frame behind frame {frame}: it is the one before it", n.title()));
                        side(self, -a)
                    }
                    Some([Side::End, Side::Good(b)]) => {
                        self.warn(format!("{}: there is no good frame before frame {frame}: it is the one behind it", n.title()));
                        side(self, b)
                    }
                    Some([Side::End, Side::End]) => {
                        self.warn(format!("{}: there is no good frame beside frame {frame}, which is not repaired", n.title()));
                        now
                    }
                    Some(_) => {
                        self.warn(format!("{}: frame {frame} lies more than {MOST} frames from a good one and is not repaired", n.title()));
                        now
                    }
                }
            }
            "flow.smooth" | "flow.denoise" => {
                let denoise = kind.id == "flow.denoise";
                let f = p.i("frames").clamp(1, 4);
                let noise = if denoise { p.pct("noise") } else { 0.0 };
                if denoise && noise <= 0.0 {
                    return Some(now);
                }
                // smoothing: a bell over time that reaches as far as it is told; noise: every frame alike, how alike it looks decides
                let s = (f as f32 + 1.0) * 0.5;
                let (mut ins, mut w) = (vec![now], vec![1.0f32]);
                for j in 1..=f {
                    for side in [-1.0, 1.0] {
                        ins.push(self.port_at(k, n, 0, self.frames_on(t, side * j as f64)));
                        w.push(if denoise { 1.0 } else { (-((j * j) as f32) / (2.0 * s * s)).exp() })
                    }
                }
                let channels = if denoise { 0 } else { p.i("channels").clamp(0, 2) };
                let r = push(self, What::Gather { w, noise, channels }, &ins);
                self.limited(now, r, mask)
            }
            "flow.warp" => {
                let at = self.reference(p);
                let image = self.port_at(k, n, 0, at);
                // at the reference it is the picture as it is
                let r = if self.frame_of(t) == self.frame_of(at) || empty(self, image) {
                    image
                } else {
                    let mut ins = vec![image];
                    for m in self.chain(t, at) {
                        ins.push(self.port_at(k, n, 1, m))
                    }
                    push(self, What::Follow, &ins)
                };
                let none = self.empty();
                match mask {
                    Some(_) => self.limited(none, r, mask),
                    None => r,
                }
            }
            _ => return None,
        })
    }
}
