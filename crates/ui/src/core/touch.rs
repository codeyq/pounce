//! Fingers and pens on the display (ui-touch). One finger is the pointer and two are the trackpad, so that every surface has one way of doing things (I-2): what
//! comes out of here are the events of those. Where there is no such display nothing comes in, and nothing is asked on any frame.
use super::input::{Event, MouseButton, Phase, TouchPhase};
use super::interact::Sense;
use super::{Id, Ui};
use pn_base::{Rect, Vec2, vec2};

/// Side of what a finger needs: small controls take it from around them, as far as nothing else is there.
pub const FINGER: f32 = 44.0;
/// So far it may tremble.
const STILL: f32 = 9.0;
/// Seconds after which it holds, and between two taps.
pub const HOLD: f64 = 0.45;
const AGAIN: f64 = 0.35;
/// Points that three fingers go before it is a swipe, points a second below which content stands still, seconds in which it slows down.
const SWIPE: f32 = 60.0;
const STOP: f32 = 20.0;
const SLOWS: f32 = 0.325;
/// Seconds after which it is forgotten how fast a finger was.
const FORGETS: f32 = 0.04;

#[derive(Copy, Clone, Debug)]
struct Finger {
    id: u64,
    from: Vec2,
    at: Vec2,
}
#[derive(Copy, Clone, Debug, Default, PartialEq)]
enum What {
    #[default]
    Nothing,
    /// It is down and has not moved: a tap, a hold or a drag.
    Waits,
    Holds,
    Drags,
    Scrolls,
    /// Two fingers: content has moved, or grown.
    Two {
        moves: bool,
        zooms: bool,
        apart: f32,
    },
    Three,
    /// What is still down has nothing more to say.
    Spent,
}
#[derive(Default)]
pub(crate) struct Touch {
    fingers: Vec<Finger>,
    what: What,
    began: f64,
    /// Where its press goes.
    on: Vec2,
    /// Content that was pushed: the place, and how fast it goes.
    rolls: Option<(Vec2, Vec2)>,
    speed: Vec2,
    /// Where the middle of two was before they moved in this frame: they come one after the other, and are read together.
    was: Option<Vec2>,
    pushed: f64,
    last: f64,
    tap: Option<(f64, Vec2, u32)>,
    taps_of_two: Option<f64>,
    by: u32,
    pen: bool,
}
impl Touch {
    pub fn rests(&self) -> bool {
        self.what == What::Nothing && self.rolls.is_none()
    }
    fn middle(&self) -> Vec2 {
        self.fingers.iter().fold(vec2(0.0, 0.0), |a, f| a + f.at) * (1.0 / self.fingers.len().max(1) as f32)
    }
    fn apart(&self) -> f32 {
        match &self.fingers[..] {
            [a, b, ..] => (a.at - b.at).len().max(1.0),
            _ => 1.0,
        }
    }
}
impl Ui {
    /// Events of fingers and pens become those of the pointer and the trackpad.
    pub(crate) fn touched(&mut self, events: Vec<Event>) -> Vec<Event> {
        if self.m.touch.rests() && !events.iter().any(|e| matches!(e, Event::Touch { .. })) {
            return events;
        }
        let mut out = Vec::with_capacity(events.len() + 4);
        self.touch_goes_on(&mut out);
        let mut by = 0;
        for e in events {
            match e {
                Event::Touch { id, pos, phase, pressure } => {
                    if phase != TouchPhase::Moved {
                        self.two_moved(&mut out)
                    }
                    self.m.touch.by = by;
                    self.finger(id, pos, phase, pressure, &mut out)
                }
                e => {
                    if let Event::By(n) = e {
                        by = n
                    }
                    out.push(e)
                }
            }
        }
        self.two_moved(&mut out);
        out
    }
    /// What has to go on without an event is asked for.
    pub(crate) fn touch_waits(&mut self) {
        match self.m.touch.what {
            _ if self.m.touch.rolls.is_some() => self.out.repaint = true,
            What::Waits => self.repaint_after((HOLD - (self.input.time - self.m.touch.began)).max(0.0) as f32 + 0.01),
            _ => {}
        }
    }
    fn touch_goes_on(&mut self, out: &mut Vec<Event>) {
        let now = self.input.time;
        let dt = (now - self.m.touch.last).clamp(0.0, 0.1) as f32;
        self.m.touch.last = now;
        if self.m.touch.what == What::Waits && now - self.m.touch.began >= HOLD {
            self.m.touch.what = What::Holds
        }
        if let Some((pos, v)) = self.m.touch.rolls {
            let on = v.len() > STOP;
            out.push(Event::Scroll { pos, delta: if on { v * dt } else { vec2(0.0, 0.0) }, precise: true, phase: if on { Phase::Momentum } else { Phase::MomentumEnded } });
            self.m.touch.rolls = on.then(|| (pos, v * (-dt / SLOWS).exp()));
        }
    }
    fn finger(&mut self, id: u64, pos: Vec2, phase: TouchPhase, pressure: Option<f32>, out: &mut Vec<Event>) {
        let now = self.input.time;
        let press = |pressure: f32| Event::Pressure { stage: 0, pressure: pressure.clamp(0.0, 1.0) };
        if let Some(p) = pressure.filter(|_| phase == TouchPhase::Began && self.m.touch.fingers.is_empty()) {
            // a pen draws where it is, at once and as hard as it is pressed
            self.m.touch.pen = true;
            self.m.touch.what = What::Drags;
            self.m.touch.fingers.push(Finger { id, from: pos, at: pos });
            let to = Event::MouseMove { pos, delta: vec2(0.0, 0.0) };
            out.extend([to, press(p), Event::MouseDown { pos, button: MouseButton::Left, clicks: self.taps(pos, now) }]);
            return;
        }
        match phase {
            TouchPhase::Began => {
                if let Some((at, _)) = self.m.touch.rolls.take() {
                    out.push(Event::Scroll { pos: at, delta: vec2(0.0, 0.0), precise: true, phase: Phase::MomentumEnded });
                }
                self.m.touch.fingers.push(Finger { id, from: pos, at: pos });
                let n = self.m.touch.fingers.len();
                let apart = self.m.touch.apart();
                self.m.touch.what = match (self.m.touch.what, n) {
                    (What::Nothing, _) => {
                        self.m.touch.began = now;
                        self.m.touch.on = self.target(pos);
                        out.push(Event::MouseMove { pos: self.m.touch.on, delta: vec2(0.0, 0.0) });
                        What::Waits
                    }
                    // (a finger that has something in hand keeps it)
                    (w @ (What::Drags | What::Spent), _) => w,
                    (What::Waits | What::Holds, 2) => What::Two { moves: false, zooms: false, apart },
                    (What::Scrolls, 2) => What::Two { moves: true, zooms: false, apart },
                    (What::Two { moves: false, zooms: false, .. }, 3) => What::Three,
                    (w, _) => w,
                };
            }
            TouchPhase::Moved => {
                let Some(i) = self.m.touch.fingers.iter().position(|f| f.id == id) else { return };
                let was = self.m.touch.middle();
                let d = pos - self.m.touch.fingers[i].at;
                self.m.touch.fingers[i].at = pos;
                let from = self.m.touch.fingers[i].from;
                let on = self.m.touch.on;
                match self.m.touch.what {
                    What::Waits | What::Holds if (pos - from).len() > STILL => {
                        if self.m.touch.what == What::Waits && self.scrolls_at(on) {
                            self.m.touch.what = What::Scrolls;
                            self.m.touch.speed = vec2(0.0, 0.0);
                            out.push(Event::Scroll { pos: on, delta: vec2(0.0, 0.0), precise: true, phase: Phase::Began });
                            self.push_content(on, pos - from, out)
                        } else {
                            self.m.touch.what = What::Drags;
                            out.push(Event::MouseDown { pos: on, button: MouseButton::Left, clicks: 1 });
                            out.push(Event::MouseMove { pos: on + (pos - from), delta: pos - from })
                        }
                    }
                    What::Drags => {
                        out.extend(pressure.map(|p| press(p)));
                        // (what was beside the finger stays beside it)
                        let at = if self.m.touch.pen { pos } else { on + (pos - from) };
                        out.push(Event::MouseMove { pos: at, delta: d })
                    }
                    What::Scrolls => self.push_content(on, d, out),
                    What::Two { .. } => _ = self.m.touch.was.get_or_insert(was),
                    What::Three => {
                        let far = self.m.touch.fingers.iter().fold(0.0, |a, f| a + (f.at.x - f.from.x)) / self.m.touch.fingers.len() as f32;
                        if far.abs() > SWIPE {
                            // (the signs of the system: to the left is +1)
                            out.push(Event::Swipe { pos: self.m.touch.middle(), delta: vec2(-far.signum(), 0.0) });
                            self.m.touch.what = What::Spent
                        }
                    }
                    _ => {}
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let Some(i) = self.m.touch.fingers.iter().position(|f| f.id == id) else { return };
                let f = self.m.touch.fingers.remove(i);
                let on = self.m.touch.on;
                let cancelled = phase == TouchPhase::Cancelled;
                let quick = now - self.m.touch.began < HOLD;
                match self.m.touch.what {
                    _ if cancelled && self.m.touch.what != What::Drags => {}
                    What::Waits => {
                        let clicks = self.taps(on, now);
                        out.push(Event::MouseDown { pos: on, button: MouseButton::Left, clicks });
                        out.push(Event::MouseUp { pos: on, button: MouseButton::Left })
                    }
                    What::Holds => {
                        out.push(Event::MouseDown { pos: on, button: MouseButton::Right, clicks: 1 });
                        out.push(Event::MouseUp { pos: on, button: MouseButton::Right })
                    }
                    // the finger that drags has let go
                    What::Drags if self.m.touch.fingers.is_empty() || i == 0 => {
                        if cancelled {
                            out.push(Event::TakeBack)
                        }
                        let at = if self.m.touch.pen { f.at } else { on + (f.at - f.from) };
                        out.push(Event::MouseUp { pos: at, button: MouseButton::Left });
                        if std::mem::take(&mut self.m.touch.pen) {
                            out.push(press(0.0))
                        }
                        self.m.touch.what = What::Spent
                    }
                    What::Scrolls => self.let_roll(on, out),
                    What::Two { moves: true, .. } => {
                        self.let_roll(f.at, out);
                        self.m.touch.what = What::Spent
                    }
                    What::Two { moves: false, zooms: false, .. } if quick && self.m.touch.fingers.is_empty() => {
                        // two taps with two fingers
                        match self.m.touch.taps_of_two.take().filter(|t| now - t < AGAIN + 0.2) {
                            Some(_) => out.push(Event::SmartZoom { pos: f.at }),
                            None => self.m.touch.taps_of_two = Some(now),
                        }
                    }
                    What::Two { zooms: true, .. } => self.m.touch.what = What::Spent,
                    _ => {}
                }
                if self.m.touch.fingers.is_empty() {
                    self.m.touch.what = What::Nothing
                }
            }
        }
    }
    /// Content goes with the middle of two fingers, and grows as they go apart.
    fn two_moved(&mut self, out: &mut Vec<Event>) {
        let (Some(was), What::Two { mut moves, mut zooms, apart }) = (self.m.touch.was.take(), self.m.touch.what) else { return };
        // (fingers go up one after the other: the one that is left neither pinches nor moves content by itself)
        if self.m.touch.fingers.len() < 2 {
            return;
        }
        let (at, now) = (self.m.touch.middle(), self.m.touch.apart());
        let far = self.m.touch.fingers.iter().fold(vec2(0.0, 0.0), |a, f| a + (f.at - f.from)) * 0.5;
        if !moves && far.len() > STILL {
            moves = true;
            self.m.touch.speed = vec2(0.0, 0.0);
            out.push(Event::Scroll { pos: at, delta: vec2(0.0, 0.0), precise: true, phase: Phase::Began });
            self.push_content(at, far - (at - was), out)
        }
        let k = now / apart;
        let mut kept = apart;
        if zooms || (k - 1.0).abs() > 0.08 {
            zooms = true;
            kept = now;
            out.push(Event::Magnify { pos: at, amount: k - 1.0 })
        }
        if moves {
            self.push_content(at, at - was, out)
        }
        self.m.touch.what = What::Two { moves, zooms, apart: kept }
    }
    /// Which tap of several at one place this is.
    fn taps(&mut self, at: Vec2, now: f64) -> u32 {
        let n = self.m.touch.tap.filter(|(t, p, _)| now - t < AGAIN && (*p - at).len() < FINGER * 0.5).map_or(1, |t| t.2 + 1);
        self.m.touch.tap = Some((now, at, n));
        n
    }
    /// What is left of a speed since it was measured.
    fn slower(&mut self) -> f32 {
        let dt = self.input.time - std::mem::replace(&mut self.m.touch.pushed, self.input.time);
        (-(dt as f32).max(1.0 / 240.0) / FORGETS).exp()
    }
    fn push_content(&mut self, pos: Vec2, d: Vec2, out: &mut Vec<Event>) {
        let k = self.slower();
        let dt = self.input.dt.max(1.0 / 240.0);
        self.m.touch.speed = self.m.touch.speed * k + d * ((1.0 - k) / dt);
        out.push(Event::Scroll { pos, delta: d, precise: true, phase: Phase::Changed })
    }
    fn let_roll(&mut self, pos: Vec2, out: &mut Vec<Event>) {
        out.push(Event::Scroll { pos, delta: vec2(0.0, 0.0), precise: true, phase: Phase::Ended });
        // (a finger that stood still before it went up has let go of nothing that moves)
        let v = self.m.touch.speed * self.slower();
        if v.len() > STOP * 4.0 {
            self.m.touch.rolls = Some((pos, v))
        }
    }
    /// What a finger at `p` is for: the control under it, else the nearest one that has not `FINGER` by itself and no other beside it there. In points of the window.
    fn target(&self, p: Vec2) -> Vec2 {
        let s = self.opts.scale.clamp(0.5, 3.0);
        let q = p * (1.0 / s);
        let (layer, id) = self.pick(q);
        let side = |r: &Rect| r.w.min(r.h);
        let room = FINGER / s;
        // (a surface is under every finger; what lies on it and is small comes first)
        let under = self.m.hits_prev.iter().find(|h| h.id == id && h.layer == layer && !id.is_none());
        if under.is_some_and(|h| side(&h.rect) <= room && h.sense.0 & (Sense::CLICK.0 | Sense::DRAG.0) != 0) {
            return p;
        }
        let near = |r: &Rect| {
            let c = vec2(q.x.clamp(r.x, r.r()), q.y.clamp(r.y, r.b()));
            (c - q).len()
        };
        let reach = |r: &Rect| {
            let (x, y) = (((room - r.w) * 0.5).max(0.0), ((room - r.h) * 0.5).max(0.0));
            q.x >= r.x - x && q.x <= r.r() + x && q.y >= r.y - y && q.y <= r.b() + y
        };
        let small = self.m.hits_prev.iter().filter(|h| h.layer == layer && h.sense.0 & (Sense::CLICK.0 | Sense::DRAG.0) != 0 && !h.sense.has(Sense::THROUGH) && side(&h.rect) <= room && reach(&h.rect));
        match small.min_by(|a, b| near(&a.rect).total_cmp(&near(&b.rect))) {
            Some(h) => {
                let r = h.rect.inset((side(&h.rect) * 0.5).min(2.0));
                vec2(q.x.clamp(r.x, r.r().max(r.x)), q.y.clamp(r.y, r.b().max(r.y))) * s
            }
            None => p,
        }
    }
    /// One finger that moves here scrolls: content that scrolls and is no canvas, and nothing under it whose value is pulled.
    fn scrolls_at(&self, p: Vec2) -> bool {
        let q = p * (1.0 / self.opts.scale.clamp(0.5, 3.0));
        let (layer, id) = self.pick(q);
        let at = |h: &&super::interact::Hit| h.layer == layer && h.rect.contains(q);
        let surface = self.m.hits_prev.iter().rev().filter(at).find(|h| h.sense.has(Sense::SCROLL));
        let pulled = self.m.hits_prev.iter().any(|h| h.id == id && id != Id::NONE && h.sense.has(Sense::VALUE));
        surface.is_some_and(|h| !h.sense.has(Sense::ZOOM)) && !pulled
    }
}
