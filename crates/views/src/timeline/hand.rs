//! A drag on the tracks as somebody does it who is told to (a lesson of the replay): where a hand takes hold, where it lets go, and what comes of it. It is tried with the very same press,
//! drag and command that a hand has, all the way in small steps and with the scrolling that comes of it, on a copy, which is put back. Nothing of it is done while no lesson asks.
use super::Timeline;
use super::drag::Drag;
use super::drop::Drops;
use super::geom::{GAP, Geom, Lane, NEW_H, Parts, TimeAxis};
use super::hit::{self, Part, Place, Quasi, ROLL};
use super::nav::{self, Reach};
use super::near::TRIM;
use super::prelude::*;

#[derive(Clone, Debug, PartialEq)]
pub enum How {
    /// As a whole; `insert`: the others make room.
    Move { insert: bool },
    /// By an edge; `ripple`: what comes later follows.
    Edge { head: bool, ripple: bool },
    /// The cut at its edge.
    Roll { head: bool },
    Slip,
    Slide,
    /// Something of the browser is dropped there.
    Drop { what: Obj, insert: bool },
}
/// What is dragged, and where it is to be then.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    pub clip: Id,
    pub how: How,
    pub start: Time,
    pub end: Time,
    /// Where in its source it begins then (slip).
    pub src_in: Time,
    /// The track that it is on then: its kind, and which of them. One that is not there yet is made.
    pub kind: TrackKind,
    pub row: usize,
}
/// On the screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub clip: Rect,
    /// Where it will be.
    pub ghost: Rect,
    pub way: [Vec2; 2],
}
type Right = Box<dyn Fn(&ProjectRef) -> bool>;
#[derive(Default)]
pub struct Hand {
    ask: Option<Ask>,
    /// What came of it is looked at by this.
    right: Option<Right>,
    /// The place that a hand takes hold at, of those that there are.
    grip: usize,
    pub shown: Option<Shown>,
    /// It was tried, and is right.
    pub came: Option<bool>,
    /// Tracks that are to be seen, the first before the others; one behind the last of its kind is one that is made.
    rows: Vec<(TrackKind, usize)>,
    /// Where a thing of the browser is taken hold of.
    pub from: Option<Vec2>,
}
impl Hand {
    /// It is shown in every frame; another one begins anew.
    pub fn show(&mut self, ask: Option<Ask>) {
        if self.ask != ask {
            *self = Hand { ask, rows: std::mem::take(&mut self.rows), ..Hand::default() }
        }
    }
    /// These tracks are scrolled to, once; where they do not fit the divider makes room.
    pub fn bring(&mut self, rows: Vec<(TrackKind, usize)>) {
        self.rows = rows
    }
    pub(super) fn brings(&self) -> bool {
        !self.rows.is_empty()
    }
    /// It is tried out, once.
    pub fn attempt(&mut self, right: Right) {
        if self.came.is_none() {
            self.right = Some(right)
        }
    }
}
/// Parts of a clip that are tried, from its left and from the top of its track.
const AT: [(f32, f32); 5] = [(0.3, 0.0), (0.5, 0.0), (0.3, 0.6), (0.6, 0.8), (0.15, 0.45)];
/// Let go here the others make room, and here they do not (parts of the height of a track: G-37).
const ROOM: f32 = 0.16;
const OVER: f32 = 0.68;
/// How long a hand takes, and how long it rests before it lets go: slowly, quickly. Both have to come right.
const HANDS: [(f32, f32); 2] = [(3.0, 1.0), (0.2, 0.0)];
const DT: f32 = 1.0 / 60.0;
/// So many times on the way it is looked at what it does.
const LOOKS: usize = 12;

impl Ask {
    fn quasi(&self) -> Quasi {
        Quasi { slip: self.how == How::Slip, slide: self.how == How::Slide, ..Quasi::default() }
    }
    fn takes(&self, p: &Part) -> bool {
        match (&self.how, p) {
            (How::Move { .. }, Part::Body) | (How::Slip, Part::Slip) | (How::Slide, Part::Slide) | (How::Roll { .. }, Part::Roll) => true,
            (How::Edge { head, ripple }, Part::Trim { edge, ripple: r }) => (*edge == Edge::Head) == *head && r == ripple,
            _ => false,
        }
    }
    /// The lane that it is on then, or where one is made.
    fn lane(&self, g: &Geom, kind: TrackKind, height: f32) -> Option<Rect> {
        let there = g.lanes.iter().find(|l| l.kind == kind && l.index == self.row).map(|l| l.r);
        there.or_else(|| match kind {
            TrackKind::Video if g.top - g.video.y >= 10.0 => Some(rect(g.video.x, (g.top - height).max(g.video.y), g.video.w, height.min(g.top - g.video.y))),
            TrackKind::Audio if g.audio.b() - g.bottom >= 10.0 => Some(rect(g.audio.x, g.bottom, g.audio.w, height.min(g.audio.b() - g.bottom))),
            _ => None,
        })
    }
    /// Where a hand takes hold, and where it lets go; the n-th way of doing it.
    fn way(&self, g: &Geom, l: &Lane, c: &Clip, n: usize) -> Option<Shown> {
        let (fx, fy) = *AT.get(n)?;
        let r = g.span(l.r, c.start, c.end());
        let view = g.part(l.kind);
        let strip = Parts::of(l.r, false).strip;
        // (the strip with the name, or a place below it)
        let y = |f: f32| if f == 0.0 { if strip.h > 0.0 { strip.cy() } else { l.r.y + l.r.h * 0.5 } } else { l.r.y + strip.h + (l.r.h - strip.h) * f };
        let to_x = |t: Time, from: Time| g.ax.x(t) - g.ax.x(from);
        let seen = |x0: f32, x1: f32| (x0.max(view.x + 2.0), x1.min(view.r() - 2.0));
        let edge = |head: bool, inside: f32| if head { (r.x + inside, to_x(self.start_of(c, true), c.start)) } else { (r.r() - inside, to_x(self.start_of(c, false), c.end())) };
        let (clip, ghost, from, to) = match self.how.clone() {
            How::Drop { .. } => return None,
            How::Move { insert } => {
                let on = self.lane(g, l.kind, l.r.h)?;
                let ghost = g.span(on, self.start, self.start + c.dur);
                let (a, b) = seen(r.x, r.r());
                let dx = to_x(self.start, c.start);
                // (at a place of it that stays in sight, and away from the sides, where the view would go on)
                let within = |m: f32| (a.max(view.x + m - dx) + 3.0, b.min(view.r() - m - dx) - 3.0);
                let (low, high) = Some(within(grammar::AUTOSCROLL_EDGE + 2.0)).filter(|w| w.0 <= w.1).unwrap_or(within(2.0));
                let px = if low <= high { (a + (b - a) * fx).clamp(low, high) } else { a + (b - a) * fx };
                let there = g.lanes.iter().any(|x| x.kind == l.kind && x.index == self.row);
                let y1 = if there { on.y + on.h * if insert { ROOM } else { OVER } } else { on.cy() };
                (r, ghost, vec2(px, y(fy)), vec2(px + dx, y1))
            }
            How::Edge { head, ripple } => {
                let (roll, trim) = (ROLL.min(r.w * 0.25), TRIM.min(r.w * 0.25));
                let (px, dx) = edge(head, (roll + trim) * 0.5);
                let h = if ripple { 0.0 } else { [0.6, 0.78, 0.45, 0.9, 0.3][n] };
                if ripple && n > 0 || ripple && strip.h <= 0.0 {
                    return None;
                }
                let (a, b) = if head { (g.ax.x(self.start_of(c, true)), r.r()) } else { (r.x, g.ax.x(self.start_of(c, false))) };
                (r, rect(a, r.y, (b - a).max(1.0), r.h), vec2(px, y(h)), vec2(px + dx, y(h)))
            }
            How::Roll { head } => {
                // (on the strip there are no transitions)
                let h = [0.0, 0.6, 0.8, 0.45, 0.3][n];
                let (px, dx) = edge(head, 1.0);
                let (a, b) = if head { (r.x + dx, r.r()) } else { (r.x, r.r() + dx) };
                (r, rect(a, r.y, (b - a).max(1.0), r.h), vec2(px, y(h)), vec2(px + dx, y(h)))
            }
            How::Slip | How::Slide => {
                let dx = if self.how == How::Slip { to_x((c.src_in - self.src_in).mul_f64(1.0 / c.speed.max(1e-6)), Time::ZERO) } else { to_x(self.start, c.start) };
                let (a, b) = seen(r.x, r.r());
                // (as far as it goes, in sight from its beginning to its end)
                let px = ((a + b) * 0.5 - dx * 0.5).clamp(a + 2.0, (b - 2.0).max(a + 2.0));
                let h = [0.6, 0.5, 0.8, 0.3, 0.0][n];
                let ghost = if self.how == How::Slide { Rect { x: r.x + dx, ..r } } else { r };
                (r, ghost, vec2(px, y(h)), vec2(px + dx, y(h)))
            }
        };
        let in_view = |p: Vec2| p.x >= view.x && p.x < view.r();
        let wide = rect(view.x, f32::MIN / 4.0, view.w, f32::MAX / 2.0);
        (in_view(from) && from.y >= view.y && from.y < view.b()).then_some(Shown { clip: clip.intersect(&wide), ghost: ghost.intersect(&wide), way: [from, vec2(to.x.clamp(view.x + 1.0, view.r() - 1.0), to.y)] }).filter(|_| in_view(to) || self.how == How::Slip)
    }
    /// Where that edge of it is then.
    fn start_of(&self, c: &Clip, head: bool) -> Time {
        match (&self.how, head) {
            // (what comes later closes up: its head stays, and what is cut off goes there)
            (How::Edge { ripple: true, .. }, true) => c.start + (c.dur - (self.end - self.start)),
            (How::Edge { ripple: true, .. }, false) => c.start + (self.end - self.start),
            (_, true) => self.start,
            (_, false) => self.end,
        }
    }
}
impl Timeline {
    /// Once in a pass, when everything has its place.
    pub(super) fn show_hand(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        let Some(ask) = self.hand.ask.clone() else { return };
        let Some(seq) = s.seq().cloned() else { return };
        if let How::Drop { what, insert } = &ask.how {
            return self.show_drop(ui, s, g, &ask, what, *insert);
        }
        let found = |id: Id, g: &Geom| seq.find(id).and_then(|(t, _, c)| Some((g.lanes.iter().find(|l| l.id == t.id)?.clone(), c.clone())));
        let Some((l, c)) = found(ask.clip, g) else {
            self.hand.shown = None;
            return;
        };
        if self.drag.is_some() {
            return;
        }
        if let Some(right) = self.hand.right.take() {
            let mut good = None;
            for n in 0..AT.len() {
                let Some(w) = ask.way(g, &l, &c, n) else { continue };
                let hit = match hit::at(&self.cx(s, &seq, g), w.way[0], ask.quasi()) {
                    Place::Clip(h) if ask.takes(&h.part) => h,
                    _ => continue,
                };
                if self.comes_right(ui, s, g, &seq, &hit, w.way, &right) {
                    good = Some(n);
                    break;
                }
            }
            self.hand.came = Some(good.is_some());
            self.hand.grip = good.unwrap_or(0);
            ui.repaint()
        }
        self.hand.shown = ask.way(g, &l, &c, self.hand.grip)
    }
    /// Something that is dropped: where, and whether that comes right.
    fn show_drop(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, ask: &Ask, what: &Obj, insert: bool) {
        let high = g.lanes.iter().find(|l| l.kind == ask.kind).map_or(48.0, |l| l.r.h);
        let there = g.lanes.iter().any(|l| l.kind == ask.kind && l.index == ask.row);
        let view = g.part(ask.kind);
        let place = ask.lane(g, ask.kind, high).map(|on| (on, vec2(g.ax.x(ask.start) + 1.0, if there { on.y + on.h * if insert { ROOM } else { OVER } } else { on.cy() })));
        let Some((on, p)) = place.filter(|(_, p)| p.x >= view.x && p.x < view.r()) else {
            self.hand.shown = None;
            return;
        };
        if let Some(right) = self.hand.right.take() {
            let from = self.hand.from.unwrap_or(vec2(p.x, g.panel.y - 60.0));
            let mut came = true;
            for hand in HANDS {
                let (good, scrolled) = self.dropped(ui, s, g, what, [from, p], hand, &right);
                came &= good;
                if !came || !scrolled {
                    break;
                }
            }
            self.hand.came = Some(came);
            ui.repaint()
        }
        let ghost = g.span(on, ask.start, ask.end).intersect(&rect(view.x, f32::MIN / 4.0, view.w, f32::MAX / 2.0));
        self.hand.shown = Some(Shown { clip: ghost, ghost, way: [p, p] })
    }
    /// What is dropped there, by a hand that goes there from outside. Gives whether it comes right, and whether something scrolled on the way.
    fn dropped(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, what: &Obj, way: [Vec2; 2], hand: (f32, f32), right: &Right) -> (bool, bool) {
        let doc = s.app.engine.doc.clone();
        let (Some(base), view) = (s.seq().cloned(), s.tl.clone()) else { return (false, false) };
        if !doc.is_copy() || s.dragging() {
            return (false, false);
        }
        let (mut g, mut d, mut reach) = (g.clone(), Drops::default(), None);
        let mut scrolled = false;
        let n = (hand.0 / DT) as usize;
        let mut call = None;
        for i in 1..=n + (hand.1 / DT) as usize {
            let p = way[0] + (way[1] - way[0]) * (i as f32 / n as f32).min(1.0);
            if !g.panel.contains(p) {
                reach = None;
                continue;
            }
            scrolled |= self.scrolls(ui, s, &mut g, &base, reach.get_or_insert(Reach::new(p)), p, true, None);
            // (where it snaps depends on where it was a moment ago)
            if (p - way[1]).len() < 24.0 && i % 3 == 0 || i >= n {
                call = self.drop_at(ui, s, &g, &mut d, std::slice::from_ref(what), p)
            }
        }
        let before = doc.snapshot();
        let came = call.and_then(|(tool, a)| s.app.call(&pn_commands::Ctx { actor: "person", ..pn_commands::Ctx::none() }, tool, a).ok()).map(|_| doc.snapshot());
        doc.show(&before);
        s.begin_frame();
        s.tl = view;
        (came.is_some_and(|p| right(&p)), scrolled)
    }
    /// The view goes on as it does while something is dragged here (`navigate`).
    fn scrolls(&self, ui: &Ui, s: &mut Session, g: &mut Geom, base: &SequenceRef, reach: &mut Reach, p: Vec2, tracks: bool, own: Option<(f32, f32)>) -> bool {
        let [dx, a, b] = reach.by(g, p, DT, tracks, own);
        let time = dx != 0.0 && nav::scroll_time(s, dx);
        let moved = time | nav::scroll_tracks(s, g, [a, b]);
        if moved {
            g.ax = TimeAxis::new(base.rate, &s.tl, g.video, ui.draw.scale);
            g.place(base, &s.tl, &self.views)
        }
        moved
    }
    /// **It is done as a hand does it**, slowly and quickly, along the arrow, on a copy that is put back.
    fn comes_right(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, h: &hit::Hit, way: [Vec2; 2], right: &Right) -> bool {
        for hand in HANDS {
            let (came, scrolled) = self.dragged(ui, s, g, seq, h, way, hand);
            if !came.is_some_and(|p| right(&p)) {
                return false;
            }
            // (where nothing scrolls it is the same)
            if !scrolled {
                break;
            }
        }
        true
    }
    fn dragged(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, h: &hit::Hit, way: [Vec2; 2], hand: (f32, f32)) -> (Option<ProjectRef>, bool) {
        let doc = s.app.engine.doc.clone();
        if !doc.is_copy() || s.dragging() || g.lanes.get(h.lane).is_none_or(|l| l.track.locked) {
            return (None, false);
        }
        let before = doc.snapshot();
        let view = s.tl.clone();
        let chosen = (s.sel.to_vec(), s.sub.to_vec(), s.held, s.trim.take());
        let input = (ui.input.mouse, ui.input.mods);
        Timeline::pressed_on(s, seq, h, grammar::SelMode::Replace);
        s.choose_clip();
        if matches!(h.part, Part::Trim { .. } | Part::Roll) {
            self.subject(s, h.clip)
        } else {
            s.sub.clear()
        }
        let mut came = None;
        let mut scrolled = false;
        if let Some(mut d) = Drag::start(s, g, h, way[0]) {
            let (mut g, mut reach, base) = (g.clone(), Reach::new(way[0]), d.base.clone());
            let n = (hand.0 / DT) as usize;
            let all = n + (hand.1 / DT) as usize;
            for i in 1..=all {
                let p = way[0] + (way[1] - way[0]) * (i as f32 / n as f32).min(1.0);
                let own = d.own_track().and_then(|(_, kind, index)| g.seen_row(kind, index));
                let moved = self.scrolls(ui, s, &mut g, &base, &mut reach, p, d.is_move(), own);
                scrolled |= moved;
                if i % (n / LOOKS).max(1) == 0 && (i <= n || moved) || i == all {
                    (ui.input.mouse, ui.input.mods) = (p, Mods::NONE);
                    d.update(ui, s, &g, &self.views)
                }
            }
            (ui.input.mouse, ui.input.mods) = input;
            let done = d.finish(s, false).is_some();
            came = done.then(|| doc.snapshot())
        }
        doc.show(&before);
        s.forget_gesture();
        s.begin_frame();
        crate::host::select(s, chosen.0);
        s.sub.clear();
        chosen.1.into_iter().for_each(|o| s.sub.add(o));
        (s.held, s.trim) = (chosen.2, chosen.3);
        s.tl = view;
        (came, scrolled)
    }
    /// The tracks that a lesson is about are scrolled into sight, with some room at their sides: what is dragged near the edge would scroll them.
    pub(super) fn bring_rows(&mut self, ui: &mut Ui, s: &mut Session, seq: &Sequence, g: &mut Geom) {
        let rows = std::mem::take(&mut self.hand.rows);
        g.place(seq, &s.tl, &self.views);
        let of = |(k, i): &(TrackKind, usize)| match (g.rows.iter().find(|r| r.0 == *k && r.1 == *i), k) {
            (Some(r), _) => Some((r.2, r.2 + r.3)),
            (None, TrackKind::Audio) => Some((g.bottom, g.bottom + NEW_H + GAP)),
            (None, TrackKind::Video) => Some((g.top - NEW_H - GAP, g.top)),
            _ => None,
        };
        let mut dy = [0.0; 2];
        for sound in [false, true] {
            let (part, edge) = (if sound { g.audio } else { g.video }, grammar::AUTOSCROLL_EDGE);
            let mut l = rows.iter().filter(|r| (r.0 == TrackKind::Audio) == sound).filter_map(of);
            let Some(mut to) = l.next() else { continue };
            // (as many of them as have room)
            let room = g.video.h + g.audio.h;
            for r in l {
                let both = (to.0.min(r.0), to.1.max(r.1));
                if both.1 - both.0 <= room - 24.0 {
                    to = both
                }
            }
            let high = to.1 - to.0;
            let want = (high + 2.0 * edge).min(room - 24.0);
            // (the first says which of the two parts gets it)
            if high > part.h && part.h + 2.0 < want && rows.first().is_some_and(|r| (r.0 == TrackKind::Audio) == sound) {
                ui.persist.set_f32("timeline/split", (if sound { room - want } else { want }) / room.max(1.0));
                // (and once more, when everything has its place)
                self.hand.rows = rows;
                return ui.relayout();
            }
            let free = ((part.h - high) * 0.5).min(edge);
            let down = if to.0 < part.y + free { part.y + free - to.0 } else { (part.b() - free - to.1).min(0.0) };
            // (more: those above the divider go up, those below it too)
            dy[sound as usize] = -down
        }
        if nav::scroll_tracks(s, g, dy) {
            ui.relayout()
        }
    }
}
