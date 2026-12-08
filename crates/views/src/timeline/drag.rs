//! Direct manipulation (GT-2, GT-4, 6.8): every drag is one command, run again from the state before the drag at every change, so the result is
//! always what is shown; one undo step at the end, Esc takes it back.
use super::geom::{Geom, Lane, TimeAxis};
use super::hit::{Hit, Part};
use super::lines::{self, Line};
use super::pull::{self, Bend, landed, stretch_chosen};
use super::prelude::*;
use super::ripple;
use super::snap::{Field, Offer, Snap};
use super::tracks::TrackViews;
use super::trans::Trans;
use serde_json::{Value, json};

/// Pointer travel in frames of the timeline: ⇧ slows it down and keeps it on one axis, scrolling under the pointer counts.
#[derive(Clone, Copy, Debug)]
pub struct Carry {
    last: f64,
    last_y: f32,
    pub frames: f64,
    pub dy: f32,
    since: Vec2,
    /// ⇧: Some(true) = time only, Some(false) = track or value only.
    pub lock: Option<bool>,
}
/// Links are ignored: the toggle is off, or `⇧N` is held (GT-5).
pub fn linked(ui: &Ui, s: &Session) -> bool {
    s.toggles.linked && !ui.quasimode("toggle.linked")
}
/// Modifiers of a press or a drag: the shift of a held `⇧N` is not careful.
pub fn mods(ui: &Ui) -> Mods {
    let m = ui.input.mods;
    if !ui.quasimode("toggle.linked") {
        return m;
    }
    [(m.ctrl(), Mods::CTRL), (m.alt(), Mods::ALT), (m.cmd(), Mods::CMD)].into_iter().filter(|x| x.0).fold(Mods::NONE, |a, x| a | x.1)
}
impl Carry {
    pub fn new(ax: &TimeAxis, p: Vec2) -> Carry {
        Carry { last: ax.frame_at(p.x), last_y: p.y, frames: 0.0, dy: 0.0, since: vec2(0.0, 0.0), lock: None }
    }
    pub fn step(&mut self, ui: &Ui, ax: &TimeAxis) {
        let f = ax.frame_at(ui.input.mouse.x);
        let d = f - self.last;
        self.last = f;
        // from the press, not from where it became a drag: the thing stays under the hand
        let dy = ui.input.mouse.y - self.last_y;
        self.last_y = ui.input.mouse.y;
        if !grammar::careful(mods(ui)) {
            (self.lock, self.since) = (None, vec2(0.0, 0.0));
            self.frames += d;
            self.dy += dy;
            return;
        }
        self.since = self.since + vec2(ui.input.delta.x, dy);
        if self.lock.is_none() && self.since.len() >= 2.0 {
            self.lock = Some(self.since.x.abs() >= self.since.y.abs());
        }
        match self.lock {
            Some(true) => self.frames += d * grammar::FINE as f64,
            Some(false) => self.dy += dy * grammar::FINE,
            None => {}
        }
    }
}
/// A clip that moves, as it was before.
#[derive(Clone)]
pub struct Moved {
    pub c: ClipRef,
    pub kind: TrackKind,
    pub index: usize,
    pub explicit: bool,
}
#[derive(Clone)]
pub enum What {
    Move { grabbed: Id, kind: TrackKind, index: usize, moved: Vec<Moved> },
    Trim { clip: Id, edge: Edge, ripple: bool },
    Roll { left: Id, right: Id },
    Slip { clip: Id },
    Slide { clip: Id },
    Fade { clip: Id, all: Vec<Id>, out: bool, start: i64, bend: Option<Bend> },
    /// Whole line, or the segment that starts at a keyframe.
    Line { clip: Id, all: Vec<Id>, seg: Option<usize>, at: Time },
    Key { clip: Id, keys: Vec<usize>, grabbed: usize },
    /// The same on an automation lane.
    /// `from`: pressed beside the line with ⌥, the value there.
    AutoLine { track: Id, param: usize, seg: Option<usize>, at: Time, from: Option<f32> },
    AutoKey { track: Id, param: usize, keys: Vec<usize>, grabbed: usize },
    Speed { clip: Id, seg: usize },
    TransDur { x: Trans, right: bool },
    TransAlign { x: Trans },
    Marker { id: Id, end: bool },
    /// A warp marker, from where it stood.
    Warp { clip: Id, at: Time },
    /// An edge of a gap: it gets longer or shorter and what is behind it moves.
    Gap { gap: pn_model::edit::Gap, head: bool },
}
pub struct Drag {
    pub what: What,
    pub base: SequenceRef,
    pub carry: Carry,
    pub snap: Option<Snap>,
    pub snap_track: Id,
    pub(super) began: bool,
    copy_label: bool,
    sent: Option<(&'static str, Value)>,
    pub err: Option<String>,
    pub plate: String,
    pub warn: bool,
    pub out: Value,
    // move
    pub df: i64,
    pub dtrack: i32,
    pub insert: bool,
    /// It goes between two clips of a storyline without gaps, where it lies now.
    pub between: bool,
    pub copy: bool,
    /// Drop into the well: a new track will be made.
    pub new_track: bool,
    /// `⇧N` was held: the partners stay where they are until the release.
    pub unlinked: bool,
    /// Linked partners of what is dragged; their edges are no targets.
    kin: HashSet<Id>,
    /// Edges that are trimmed along: the other chosen ones, when the dragged one is chosen.
    with: Vec<(Id, Edge)>,
    /// Locked track with a linked partner: a ripple would take them apart (G-97 e).
    locked: Option<String>,
    /// Change that was asked for and what became of it, in frames.
    pub asked: i64,
    pub applied: i64,
    /// Where the press was, and the axis that a drag of a line keeps (G-20).
    pub(super) press: Vec2,
    pub(super) keep: grammar::Keep,
    /// It began with ⌥: something new is made.
    pub(super) makes: bool,
    /// The speed lane of the clip is open: its line lies below.
    speed: bool,
    /// A keyframe came out of a line: it stays selected.
    pub pulled: bool,
    /// Lines: what is done to keyframes (the name of the act, the same in rows and in the graph; None: a value is changed), and the parameter.
    pub(super) act: Option<&'static str>,
    pub(super) named: &'static str,
}
/// "+00:12", "−01:02:03".
pub fn delta_text(rate: FrameRate, df: i64) -> String {
    let n = rate.nominal();
    let a = df.abs();
    let (f, s, m, h) = (a % n, a / n % 60, a / n / 60 % 60, a / n / 3600);
    let sign = if df < 0 { "−" } else { "+" };
    if h > 0 {
        format!("{sign}{h:02}:{m:02}:{s:02}:{f:02}")
    } else if m > 0 {
        format!("{sign}{m:02}:{s:02}:{f:02}")
    } else {
        format!("{sign}{s:02}:{f:02}")
    }
}
/// A length in the form of every other time of the timeline (G-76).
pub fn dur_text(q: &Sequence, d: Time) -> String {
    q.rate.timecode(q.rate.to_frame_round(d).max(0), q.drop_frame)
}
fn clip_addr(id: Id) -> String {
    format!("clip:{id}")
}
fn frames(n: i64) -> Value {
    json!(format!("{n}f"))
}
/// Keyframes as the parameter commands take them.
fn keys_json(k: &Line, keys: &[Keyframe]) -> Value {
    pn_model::spoken::show_json(k.said(), &pn_model::params::keys_view(k.def, keys, k.set.around(k.def.id)))
}
/// The dragged edges first: what they do is what is asked for.
fn together(op: &str, own: &[(Id, Edge)], with: &[(Id, Edge)], df: i64, linked: bool) -> Value {
    let mut v = own.to_vec();
    v.extend(with.iter().filter(|x| !own.contains(x)));
    let mut a = json!({"op": op, "edits": crate::verbs::object::edges_json(&v), "delta": frames(df), "linked": linked});
    if op == "resize" {
        a["overwrite"] = json!(true);
    }
    a
}
/// A ripple trim as the switch of the timeline has it (GT-6): with `toggle.keepSync` no track loses sync. (A cut that is named on both sides rolls.)
pub fn in_sync(s: &Session, mut a: Value, ripple: bool) -> Value {
    let rolls = a["edits"].as_array().filter(|v| v.len() == 2).is_some_and(|v| {
        let of = |x: &Value| Some((pn_commands::id_of(&x["clip"])?, x["edge"] == "head"));
        let Some((l, r)) = of(&v[0]).zip(of(&v[1])).map(|(x, y)| if x.1 { (y, x) } else { (x, y) }) else { return false };
        !l.1 && r.1 && s.seq().and_then(|q| q.find(r.0)).is_some_and(|(t, i, _)| t.adjacent_prev(i).is_some_and(|c| c.id == l.0))
    });
    if ripple && s.toggles.keep_sync && !rolls {
        a["keep_sync"] = json!(true);
        if let Some(o) = a.as_object_mut() {
            o.remove("overwrite");
        }
    }
    a
}
/// The other chosen cuts, when an edge that is pressed is one of several that are chosen.
pub(super) fn along(s: &Session, seq: &Sequence, h: &Hit) -> Vec<(Id, Edge)> {
    let own = match h.part {
        Part::Trim { edge, .. } => vec![(h.clip, edge)],
        Part::Roll => vec![(h.clip, Edge::Head), (h.left, Edge::Tail)],
        _ => return vec![],
    };
    let chosen: Vec<(Id, Edge)> = s.sel.iter().filter_map(|o| if let Obj::Cut(c, e) = o { Some((*c, *e)) } else { None }).collect();
    // both sides of one cut are one edit
    let point = |x: &(Id, Edge)| {
        let (k, i, c) = seq.find(x.0)?;
        let left = if x.1 == Edge::Tail { Some(c.id) } else { k.adjacent_prev(i).map(|l| l.id) };
        Some((k.id, left, if x.1 == Edge::Head { c.start } else { c.end() }))
    };
    if !own.iter().any(|x| chosen.contains(x)) || chosen.iter().all(|x| point(x) == point(&own[0])) {
        return vec![];
    }
    chosen.into_iter().filter(|x| !own.contains(x)).collect()
}
impl Drag {
    pub fn new(s: &Session, g: &Geom, what: What, press: Vec2) -> Option<Drag> {
        let base = s.seq()?.clone();
        let kin = kin(&base, &what);
        let locked = base.tracks().find(|t| t.locked && !kin.is_empty() && t.clips.iter().any(|c| kin.contains(&c.id))).map(|t| t.id);
        Some(Drag {
            what,
            unlinked: false,
            locked: locked.map(|i| trf("cut.track_locked", &[("track", &base.track_label(i))])),
            base,
            kin,
            with: vec![],
            carry: Carry::new(&g.ax, press),
            snap: None,
            snap_track: 0,
            began: false,
            copy_label: false,
            sent: None,
            err: None,
            plate: String::new(),
            warn: false,
            out: Value::Null,
            df: 0,
            dtrack: 0,
            insert: false,
            between: false,
            copy: false,
            new_track: false,
            asked: 0,
            applied: 0,
            press,
            makes: false,
            keep: grammar::Keep::default(),
            speed: false,
            pulled: false,
            act: None,
            named: "",
        })
    }
    /// What a drag from this place does; None when it does nothing.
    pub fn start(s: &mut Session, g: &Geom, h: &Hit, press: Vec2) -> Option<Drag> {
        let seq = s.seq()?.clone();
        let l = &g.lanes[h.lane];
        let same_kind = |s: &Session| -> Vec<Id> {
            let all = s.ids(Kind::Clip);
            if all.len() > 1 && all.contains(&h.clip) { all.into_iter().filter(|i| seq.find(*i).is_some_and(|f| f.0.kind == l.kind)).collect() } else { vec![h.clip] }
        };
        let kind = match h.part {
            Part::Body => {
                let mut ids = s.ids(Kind::Clip);
                if !ids.contains(&h.clip) {
                    ids = vec![h.clip];
                }
                let moved = moved_set(&seq, &ids, s.toggles.linked);
                What::Move { grabbed: h.clip, kind: l.kind, index: l.index, moved }
            }
            Part::Trim { edge, ripple } => What::Trim { clip: h.clip, edge, ripple },
            Part::Roll => What::Roll { left: h.left, right: h.clip },
            Part::Slip => What::Slip { clip: h.clip },
            Part::Slide => What::Slide { clip: h.clip },
            Part::Fade { out } | Part::FadeLine { out } => {
                let c = seq.clip(h.clip)?;
                let bend = pull::bend(g, l, c, h, out, press);
                What::Fade { clip: h.clip, all: same_kind(s), out, start: seq.rate.to_frame_round(if out { c.fade_out } else { c.fade_in }), bend }
            }
            Part::Line => {
                let c = seq.clip(h.clip)?;
                let k = lines::of(s, &seq, l, c, h.parts.body)?;
                let t = Time((g.ax.frame_at(press.x) * g.ax.fd) as i64);
                let seg = segment(&k, k.local(t));
                let all = if seg.is_none() && k.target == clip_addr(h.clip) { same_kind(s) } else { vec![h.clip] };
                What::Line { clip: h.clip, all, seg, at: t }
            }
            Part::Key(i) => {
                let c = seq.clip(h.clip)?;
                let k = lines::of(s, &seq, l, c, h.parts.body)?;
                let addr = k.addr();
                let mut keys: Vec<usize> = k.keys().iter().enumerate().filter(|(_, q)| s.sub.contains(&Obj::Key(addr.as_str().into(), q.t))).map(|x| x.0).collect();
                if !keys.contains(&i) {
                    keys = vec![i];
                }
                What::Key { clip: h.clip, keys, grabbed: i }
            }
            Part::Speed(seg) => What::Speed { clip: h.clip, seg },
            Part::SpeedLane => return None,
            Part::TransBody => What::TransAlign { x: h.trans.clone()? },
            Part::TransFrom => What::TransDur { x: h.trans.clone()?, right: false },
            Part::TransTo => What::TransDur { x: h.trans.clone()?, right: true },
            Part::Marker(id) => What::Marker { id, end: false },
            Part::Warp(at) => What::Warp { clip: h.clip, at },
        };
        let mut d = Drag::new(s, g, kind, press)?;
        d.speed = h.parts.speed.h > 0.0;
        d.with = along(s, &seq, h);
        let ids: Vec<Id> = d.with.iter().map(|x| x.0).collect();
        d.kin.extend(pn_model::edit::expand_linked(&seq, &ids));
        Some(d)
    }
    pub fn clips(&self) -> Vec<Id> {
        match &self.what {
            What::Move { moved, .. } => moved.iter().map(|m| m.c.id).collect(),
            What::Trim { clip, .. } if !self.with.is_empty() => self.with.iter().map(|x| x.0).chain([*clip]).collect(),
            What::Trim { clip, .. } | What::Slip { clip } | What::Slide { clip } | What::Fade { clip, .. } | What::Line { clip, .. } | What::Key { clip, .. } | What::Speed { clip, .. } => vec![*clip],
            What::Roll { left, right } => self.with.iter().map(|x| x.0).chain([*left, *right]).collect(),
            What::TransDur { x, .. } | What::TransAlign { x } => vec![x.clip],
            _ => vec![],
        }
    }
    /// Copies that the command made.
    pub fn made(&self) -> Vec<Id> {
        self.out["clips"].as_array().into_iter().flatten().filter_map(pn_commands::id_of).collect()
    }
    /// Several chosen edges are trimmed.
    pub fn several(&self) -> bool {
        !self.with.is_empty()
    }
    pub fn is_move(&self) -> bool {
        matches!(self.what, What::Move { .. })
    }
    /// The track that a clip lies on which is dragged as a whole: which of those before the drag.
    pub fn own_track(&self) -> Option<(SequenceRef, TrackKind, usize)> {
        if let What::Move { kind, index, .. } = self.what { Some((self.base.clone(), kind, index)) } else { None }
    }
    /// Name of the undo step.
    fn label(&self) -> String {
        let name = |id: Id| self.base.clip(id).map(|c| crate::objects::clip_name(c).to_string()).unwrap_or_default();
        // of several cuts their number
        let several = |own: (Id, Edge)| {
            let mut v = self.with.clone();
            v.push(own);
            format!("{} {}", crate::verbs::cut::cuts(&self.base, &v), Kind::Cut.name())
        };
        match &self.what {
            What::Move { moved, .. } => {
                let verb = tr(if self.copy { "tl.copy" } else { "tl.move" });
                let n = moved.iter().filter(|m| m.explicit).count();
                if n > 1 { format!("{verb} · {}", trf("tl.n_clips", &[("n", &n.to_string())])) } else { format!("{verb} · {}", moved.iter().find(|m| m.explicit).map(|m| m.c.name.as_str()).unwrap_or_default()) }
            }
            What::Trim { clip, ripple, edge } => format!("{} · {}", tr(if *ripple { "tl.ripple" } else { "tl.trim" }), if self.several() { several((*clip, *edge)) } else { name(*clip) }),
            What::Roll { right, .. } => format!("{} · {}", tr("tl.roll"), if self.several() { several((*right, Edge::Head)) } else { name(*right) }),
            What::Slip { clip } => format!("{} · {}", tr("tl.slip"), name(*clip)),
            What::Slide { clip } => format!("{} · {}", tr("tl.slide"), name(*clip)),
            What::Fade { clip, out, .. } => format!("{} · {}", tr(if *out { "tl.fade_out" } else { "tl.fade_in" }), name(*clip)),
            What::Line { clip, .. } | What::Key { clip, .. } => match self.act {
                Some(k) => format!("{} · {}", tr(k), self.named),
                None => format!("{} · {}", self.named, name(*clip)),
            },
            What::AutoLine { track, .. } | What::AutoKey { track, .. } => match self.act {
                Some(k) => format!("{} · {} · {}", tr(k), self.base.track_label(*track), self.named),
                None => format!("{} · {}", self.named, self.base.track_label(*track)),
            },
            What::Speed { clip, .. } => format!("{} · {}", tr("tl.speed"), name(*clip)),
            What::TransDur { x, .. } | What::TransAlign { x } => format!("{} · {}", Kind::Transition.name(), x.name),
            What::Marker { .. } => Kind::Marker.name().to_string(),
            What::Warp { clip, .. } => format!("{} · {}", tr("produce.warp").text, name(*clip)),
            What::Gap { gap, .. } => format!("{} · {}", Kind::Gap.name(), self.base.track_label(gap.track)),
        }
    }
    pub(super) fn send(&mut self, s: &mut Session, tool: &'static str, args: Value) {
        if self.sent.as_ref().is_some_and(|x| x.0 == tool && x.1 == args) {
            return;
        }
        // a copy is another step than a move: its name is set when the step opens
        if self.began && self.copy_label != self.copy {
            let _ = s.drag(EditPhase::Cancel, "", tool, Value::Null);
            self.began = false;
        }
        let phase = if self.began { EditPhase::Change } else { EditPhase::Begin };
        let label = self.label();
        self.began = true;
        self.copy_label = self.copy;
        match s.drag_out(phase, &label, tool, args.clone()) {
            Ok(o) => (self.err, self.out) = (None, o.json),
            Err(e) => {
                // nothing half done stays while the place is invalid
                let doc = s.app.engine.doc.clone();
                let _ = doc.gesture(|_| Ok(()));
                let p = doc.snapshot();
                (s.f.seq, s.f.p) = (p.active().cloned(), p);
                self.err = Some(e);
            }
        }
        self.sent = Some((tool, args));
    }
    /// The state the drag began with, when nothing is asked.
    pub(super) fn rest(&mut self, s: &mut Session) {
        if self.began {
            let doc = s.app.engine.doc.clone();
            let _ = doc.gesture(|_| Ok(()));
            let p = doc.snapshot();
            (s.f.seq, s.f.p) = (p.active().cloned(), p);
        }
        (self.sent, self.err) = (None, None);
    }
    /// Ends the drag. Returns the result of the command when it was kept.
    pub fn finish(&mut self, s: &mut Session, cancel: bool) -> Option<Value> {
        s.trim = None;
        if !self.began {
            return None;
        }
        match self.sent.clone() {
            Some((tool, args)) if !cancel && self.err.is_none() => match s.drag_out(EditPhase::End, "", tool, args) {
                Ok(o) => Some(o.json),
                Err(e) => {
                    self.err = Some(e);
                    None
                }
            },
            _ => {
                let _ = s.drag(EditPhase::Cancel, "", "", Value::Null);
                None
            }
        }
    }
    /// Why it did nothing, for those who cannot see it.
    pub fn nothing(&self, out: Option<&Value>) -> Option<String> {
        let trim = matches!(self.what, What::Trim { .. } | What::Roll { .. } | What::Slip { .. } | What::Slide { .. });
        match out {
            None => Some(self.err.clone().unwrap_or_else(|| "it was let go where it was".into())),
            Some(_) if trim && self.asked != 0 && self.applied == 0 => Some("there is nothing left in that direction".into()),
            Some(_) => None,
        }
    }
    /// Frames to move by: the pointer's travel, snapped or landed on a target. `bases` are the offered edges before the drag.
    pub(super) fn travel(&mut self, ui: &Ui, s: &Session, g: &Geom, bases: &[(Time, Id)], moving: &dyn Fn(Id) -> bool) -> i64 {
        let ax = &g.ax;
        let want = if self.carry.lock == Some(false) { 0.0 } else { self.carry.frames };
        let home: Vec<Time> = bases.iter().map(|b| b.0).collect();
        let base = self.base.clone();
        let moving = |i: Id| moving(i) || !self.unlinked && self.kin.contains(&i);
        let f = Field { s, seq: &base, g, moving: &moving, home: &home, playhead: true, keys: &[] };
        let offers: Vec<Offer> = bases.iter().map(|b| Offer { t: b.0 + Time((want * ax.fd) as i64) }).collect();
        let m = mods(ui);
        self.snap = if want == 0.0 {
            None
        } else if grammar::stepped(m) {
            f.land(&offers)
        } else if s.toggles.snap && !grammar::careful(m) {
            f.snap(&offers, self.snap.as_ref())
        } else {
            None
        };
        match &self.snap {
            Some(k) => {
                self.snap_track = bases.get(k.offer).map_or(0, |b| b.1);
                // the matched edge lies exactly on the target
                let b = bases.get(k.offer).map_or(Time::ZERO, |b| b.0);
                ax.rate.to_frame_round(k.t) - ax.rate.to_frame_round(b)
            }
            None => want.round() as i64,
        }
    }
    /// One pass of the drag.
    pub fn update(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, tv: &TrackViews) {
        self.carry.step(ui, &g.ax);
        self.warn = false;
        let m = mods(ui);
        if ui.quasimode("toggle.linked") {
            ui.use_quasimode();
            self.unlinked = true;
            if let What::Move { moved, .. } = &mut self.what {
                moved.retain(|x| x.explicit);
            }
        }
        let linked = s.toggles.linked && !self.unlinked;
        let rate = g.ax.rate;
        match self.what.clone() {
            What::Move { grabbed, kind, index, moved } => self.move_clips(ui, s, g, grabbed, kind, index, &moved),
            What::Trim { clip, edge, ripple } => {
                let Some((track, _, c)) = self.base.find(clip).map(|f| (f.0.id, f.1, f.2.clone())) else { return };
                let at = if edge == Edge::Head { c.start } else { c.end() };
                let with = self.with.clone();
                let own = |i: Id| i == clip || with.iter().any(|x| x.0 == i);
                let df = self.travel(ui, s, g, &[(at, track)], &own);
                self.asked = df;
                let op = if ripple { "ripple" } else { "resize" };
                if df == 0 || ripple && linked && self.locked.is_some() {
                    self.rest(s);
                    self.err = self.locked.clone().filter(|_| df != 0);
                } else if with.is_empty() {
                    let a = json!({"op": op, "clip": clip_addr(clip), "edge": edge.id(), "delta": frames(df), "linked": linked, "overwrite": !ripple});
                    self.send(s, "trim", in_sync(s, a, ripple));
                } else {
                    let a = together(op, &[(clip, edge)], &with, df, linked);
                    self.send(s, "trim", in_sync(s, a, ripple));
                }
                let now = s.seq().and_then(|q| q.clip(clip)).cloned().unwrap_or(c.clone());
                let moved = if edge == Edge::Tail { now.dur - c.dur } else { c.dur - now.dur };
                self.applied = if with.is_empty() { rate.to_frame_round(moved) } else { self.went(df) };
                self.limit(rate, df);
                self.plate = format!("{}  {}", delta_text(rate, self.applied), dur_text(&self.base, now.dur));
                if self.err.is_none() && self.applied != 0 {
                    let m = s.seq().map(|q| ripple::moves(&self.base, q, &|i| own(i) || self.kin.contains(&i), Some(g)).stayed(&self.out));
                    if let Some(x) = m.map(|m| m.text()).filter(|x| !x.is_empty()) {
                        self.plate += "  ";
                        self.plate += &x;
                    }
                }
                self.two_up(s, clip, edge);
            }
            What::Gap { gap, head } => {
                let df = self.travel(ui, s, g, &[(if head { gap.from } else { gap.to }, gap.track)], &|_| false);
                self.asked = df;
                if df == 0 {
                    self.rest(s)
                } else {
                    let args = json!({"op": "trim", "gaps": [crate::verbs::gap::addr(&self.base, &gap)], "edge": if head { "head" } else { "tail" }, "delta": frames(df)});
                    self.send(s, "gap", args)
                }
                // closed on the way it is none; it is again when the pointer comes back
                let o = Obj::Gap(gap.track, gap.from);
                let now = s.seq().and_then(|q| crate::verbs::gap::of(q, &o)).map_or(Time::ZERO, |x| x.dur());
                if now.0 > 0 && !s.sel.contains(&o) {
                    s.sel.replace(o);
                    s.held = true;
                }
                let longer = rate.to_frame_round(now - gap.dur());
                self.applied = if head { -longer } else { longer };
                self.limit(rate, df);
                self.plate = format!("{}  {}", delta_text(rate, self.applied), dur_text(&self.base, now));
                if self.err.is_none() && self.applied != 0 {
                    let m = s.seq().map(|q| ripple::moves(&self.base, q, &|_| false, Some(g)).stayed(&self.out));
                    if let Some(x) = m.map(|m| m.text()).filter(|x| !x.is_empty()) {
                        self.plate += "  ";
                        self.plate += &x;
                    }
                }
            }
            What::Roll { left, right } => {
                let Some((track, c)) = self.base.find(right).map(|f| (f.0.id, f.2.clone())) else { return };
                let with = self.with.clone();
                let df = self.travel(ui, s, g, &[(c.start, track)], &|i| i == left || i == right || with.iter().any(|x| x.0 == i));
                self.asked = df;
                if df == 0 {
                    self.rest(s)
                } else if with.is_empty() {
                    self.send(s, "trim", json!({"op": "roll", "clip": clip_addr(right), "edge": "head", "delta": frames(df), "linked": linked}))
                } else {
                    // the others as they are chosen: cuts roll, edges alone cover what is beside them
                    self.send(s, "trim", together("resize", &[(right, Edge::Head), (left, Edge::Tail)], &with, df, linked))
                }
                let now = s.seq().and_then(|q| q.clip(right)).map_or(c.start, |x| x.start);
                self.applied = if with.is_empty() { rate.to_frame_round(now - c.start) } else { self.went(df) };
                self.limit(rate, df);
                self.plate = format!("{}  {}", delta_text(rate, self.applied), timecode(&self.base, now));
                self.two_up(s, right, Edge::Head);
            }
            What::Slip { clip } => {
                let Some(c) = self.base.clip(clip).cloned() else { return };
                // dragging to the right shows earlier media
                let df = if self.carry.lock == Some(false) { 0 } else { self.carry.frames.round() as i64 };
                let df = if grammar::stepped(m) { (df as f64 / rate.nominal() as f64).round() as i64 * rate.nominal() } else { df };
                self.asked = -df;
                if df == 0 { self.rest(s) } else { self.send(s, "trim", json!({"op": "slip", "clip": clip_addr(clip), "delta": frames(-df), "linked": linked})) }
                let now = s.seq().and_then(|q| q.clip(clip)).cloned().unwrap_or(c.clone());
                let moved = if c.speed > 0.0 { (now.src_in - c.src_in).mul_f64(1.0 / c.speed) } else { Time::ZERO };
                self.applied = if c.remap.len() > 1 { rate.to_frame_round(now.key_origin - c.key_origin) } else { rate.to_frame_round(moved) };
                self.limit(rate, -df);
                self.plate = format!("{}  {}", delta_text(rate, self.applied), source_timecode(&s.f.p, &now));
                self.four_up(s, clip, true);
            }
            What::Slide { clip } => {
                let Some((track, c)) = self.base.find(clip).map(|f| (f.0.id, f.2.clone())) else { return };
                let df = self.travel(ui, s, g, &[(c.start, track), (c.end(), track)], &|i| i == clip);
                self.asked = df;
                if df == 0 { self.rest(s) } else { self.send(s, "trim", json!({"op": "slide", "clip": clip_addr(clip), "delta": frames(df), "linked": linked})) }
                let now = s.seq().and_then(|q| q.clip(clip)).map_or(c.start, |x| x.start);
                self.applied = rate.to_frame_round(now - c.start);
                self.limit(rate, df);
                self.plate = format!("{}  {}", delta_text(rate, self.applied), timecode(&self.base, now));
                self.four_up(s, clip, false);
            }
            What::Fade { clip, all, out, start, bend } => self.fade(ui, s, g, clip, &all, out, start, bend.as_ref()),
            What::Line { clip, all, seg, at } => {
                let Some(l) = g.lanes.iter().find(|l| self.base.find(clip).is_some_and(|f| f.0.id == l.id)).cloned() else { return };
                let base = self.base.clone();
                let Some(c) = base.clip(clip) else { return };
                let body = super::geom::Parts::of(l.r, self.speed).body;
                let Some(k) = lines::of(s, &base, &l, c, body) else { return };
                self.line(ui, s, g, &k, seg, &all, (at, None));
            }
            What::Key { clip, keys, grabbed } => {
                let Some(l) = g.lanes.iter().find(|l| self.base.find(clip).is_some_and(|f| f.0.id == l.id)).cloned() else { return };
                let base = self.base.clone();
                let Some(c) = base.clip(clip) else { return };
                let body = super::geom::Parts::of(l.r, self.speed).body;
                let Some(k) = lines::of(s, &base, &l, c, body) else { return };
                self.keys(ui, s, g, &k, &keys, grabbed);
            }
            What::AutoLine { track, param, seg, at, from } => {
                let Some((l, r)) = auto_lane(g, track, param) else { return };
                let base = self.base.clone();
                let Some(t) = base.track(track) else { return };
                let k = lines::of_track(&l, t, param, r, base.duration());
                self.line(ui, s, g, &k, seg, &[], (at, from));
            }
            What::AutoKey { track, param, keys, grabbed } => {
                let Some((l, r)) = auto_lane(g, track, param) else { return };
                let base = self.base.clone();
                let Some(t) = base.track(track) else { return };
                let k = lines::of_track(&l, t, param, r, base.duration());
                self.keys(ui, s, g, &k, &keys, grabbed);
            }
            What::Speed { clip, seg } => self.speed(ui, s, g, clip, seg),
            What::TransDur { x, right } => {
                let at = if right { x.to } else { x.from };
                let track = self.base.find(x.clip).map_or(0, |f| f.0.id);
                let df = self.travel(ui, s, g, &[(at, track)], &|_| false);
                let grow = if right { df } else { -df };
                // the other end keeps its share of the cut
                let share = match (x.joined, x.edge, right) {
                    (true, _, true) => 1.0 - x.align as f64,
                    (true, _, false) => x.align as f64,
                    _ => 1.0,
                };
                let n = rate.to_frame_round(x.dur);
                let want = (n + (grow as f64 / share.max(0.05)).round() as i64).max(1);
                if want == n { self.rest(s) } else { self.transition(s, &x, rate.from_frame(want), x.align) }
                let now = s.seq().and_then(|q| q.clip(x.clip)).and_then(|c| if x.edge == Edge::Head { c.head.clone() } else { c.tail.clone() }).map_or(x.dur, |t| t.dur);
                (self.asked, self.applied) = (want, rate.to_frame_round(now));
                self.warn |= self.applied < want;
                self.plate = trf("tl.frames", &[("n", &self.applied.to_string())]);
            }
            What::TransAlign { x } => {
                if !x.joined {
                    self.plate = tr("tl.no_alignment").text.into();
                    return;
                }
                let n = rate.to_frame_round(x.dur).max(1);
                let before = rate.to_frame_round(x.cut - x.from);
                let mut b = before - self.carry.frames.round() as i64;
                // start, centre and end of the cut attract
                let stops = [0, n / 2, n];
                let near = stops.into_iter().min_by_key(|v| (v - b).abs()).unwrap_or(b);
                let reach = (grammar::SNAP_IN as f64 / g.ax.ppf).max(1.0) as i64;
                if grammar::stepped(m) || s.toggles.snap && !grammar::careful(m) && (near - b).abs() <= reach {
                    b = near;
                }
                b = b.clamp(0, n);
                let align = pn_model::edit::align_for(rate.from_frame(b), rate.from_frame(n));
                if b == before { self.rest(s) } else { self.transition(s, &x, x.dur, align) }
                self.plate = match b {
                    0 => tr("tl.at_start").text.into(),
                    b if b == n => tr("tl.at_end").text.into(),
                    b if b * 2 == n || b * 2 + 1 == n => tr("tl.centred").text.into(),
                    b => format!("{b} | {}", n - b),
                };
            }
            What::Warp { clip, at } => {
                let df = self.travel(ui, s, g, &[(at, 0)], &|_| false);
                let t = at + Time(rate.from_frame(df).0);
                if df == 0 {
                    self.rest(s)
                } else {
                    self.send(s, "keyframe", json!({"op": "move", "target": format!("clip:{clip}"), "param": "warp", "at": at.secs(), "to": t.secs()}));
                    self.plate = format!("{} {}", if df > 0 { "+" } else { "−" }, dur_text(&self.base, Time(rate.from_frame(df.abs()).0)));
                }
            }
            What::Marker { id, end } => {
                let Some(k) = crate::marks::find(&self.base, id) else { return };
                // one of a clip stays in its clip
                let own = crate::marks::owner(&self.base, id).and_then(|c| self.base.clip(c).cloned());
                let at = if end { k.t + k.dur } else { k.t };
                let copy = grammar::makes_copy(m) && !end;
                self.copy = copy;
                let df = self.travel(ui, s, g, &[(at, 0)], &|_| false);
                let t = rate.from_frame((rate.to_frame_round(at) + df).max(0));
                let t = match &own {
                    Some(c) if !end => t.clamp(c.start, (c.end() - rate.frame_dur()).max(c.start)),
                    _ => t,
                };
                if df == 0 && !copy {
                    self.rest(s);
                } else if end {
                    let d = (t - k.t).max(Time::ZERO);
                    self.send(s, "marker", json!({"op": "set", "id": format!("marker:{id}"), "dur": frames(rate.to_frame_round(d))}));
                } else if copy {
                    let mut a = json!({"op": "add", "at": frames(rate.to_frame_round(t)), "name": k.name, "note": k.note, "dur": frames(rate.to_frame_round(k.dur))});
                    if k.color != LabelColor::None {
                        a["color"] = json!(k.color);
                    }
                    if !k.keywords.is_empty() {
                        a["keywords"] = json!(k.keywords);
                    }
                    if let Some(c) = &k.chapter {
                        a["role"] = json!("chapter");
                        if !c.title.is_empty() {
                            a["title"] = json!(c.title);
                        }
                        if c.thumb != Time::ZERO {
                            a["thumbnail"] = json!(frames(rate.to_frame_round(t + c.thumb).clamp(0, self.base.frame_count())));
                        }
                    }
                    if let Some(c) = &own {
                        a["clip"] = json!(clip_addr(c.id));
                    }
                    self.send(s, "marker", a);
                } else {
                    self.send(s, "marker", json!({"op": "set", "id": format!("marker:{id}"), "at": frames(rate.to_frame_round(t))}));
                }
                self.plate = if end { dur_text(&self.base, (t - k.t).max(Time::ZERO)) } else { format!("{}{}  {}", if copy { "+ " } else { "" }, delta_text(rate, df), timecode(&self.base, t)) };
            }
        }
        let _ = tv;
        if let Some(e) = &self.err {
            (self.plate, self.warn) = (e.clone(), true);
        }
    }
    /// What a trim of several edges went, asked for `df`.
    fn went(&self, df: i64) -> i64 {
        if df == 0 || self.err.is_some() { 0 } else { self.out["applied_f"].as_i64().unwrap_or(df) }
    }
    fn limit(&mut self, rate: FrameRate, df: i64) {
        self.warn = self.err.is_none() && self.applied != df;
        let _ = rate;
    }
    /// The plate with what stopped the drag.
    pub fn plate_text(&self) -> String {
        match self.what {
            What::Trim { .. } | What::Roll { .. } | What::Slip { .. } | What::Slide { .. } if self.warn && self.err.is_none() => {
                let missing = (self.asked - self.applied).abs().to_string();
                format!("{}  {}", self.plate, trf("tl.no_media", &[("n", &missing)]))
            }
            _ => self.plate.clone(),
        }
    }
    fn transition(&mut self, s: &mut Session, x: &Trans, dur: Time, align: f32) {
        let t = self.base.clip(x.clip).and_then(|c| if x.edge == Edge::Head { c.head.clone() } else { c.tail.clone() });
        let Some(t) = t else { return };
        let mut a = transition_again(&s.f.p, &t);
        (a["op"], a["clips"], a["edge"]) = (json!("set"), json!([clip_addr(x.clip)]), json!(x.edge.id()));
        (a["dur"], a["align"]) = (json!(frames(self.base.rate.to_frame_round(dur))), json!(align));
        self.send(s, "transition", a);
    }
    // -------------------------------------------------------------- values
    #[allow(clippy::too_many_arguments)]
    fn line(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, k: &Line, seg: Option<usize>, all: &[Id], (at, from): (Time, Option<f32>)) {
        self.named = crate::params::param_name(k.def);
        self.act = seg.map(|_| "keys.move");
        // a line with keyframes gives one where it is pulled, with ⌥ one without them too; a stretch whose ends are both selected moves as one
        let new = match seg {
            Some(i) => !stretch_chosen(s, k, i),
            None => self.makes,
        };
        if k.scalar() && (from.is_some() || new) {
            self.pull(ui, s, g, k, at, from);
            return;
        }
        let dy = if self.carry.lock == Some(true) { 0.0 } else { self.carry.dy };
        let step = |v: f32| landed(ui, k, v, dy);
        let id = k.def.id;
        match seg {
            // (what has no height is not pulled up)
            Some(_) if !k.scalar() => self.rest(s),
            Some(i) => {
                let mut keys = k.keys().to_vec();
                let Some(v0) = keys.get(i).map(|q| q.v[0]) else { return };
                let d = step(k.moved(v0, dy)) - v0;
                for j in [i, i + 1] {
                    if let Some(q) = keys.get_mut(j) {
                        q.v[0] = (q.v[0] + d).clamp(k.def.min, k.def.max);
                    }
                }
                if d == 0.0 { self.rest(s) } else { self.send(s, "param_set", json!({"targets": [k.target], "values": {id: keys_json(k, &keys)}})) }
                self.plate = format!("{}  {}", crate::params::param_name(k.def), k.text(v0 + d));
            }
            None => {
                let v0 = k.value(k.from);
                let v = step(k.moved(v0, dy));
                if v == v0 {
                    self.rest(s);
                } else if all.len() > 1 {
                    let t: Vec<String> = all.iter().map(|i| clip_addr(*i)).collect();
                    self.send(s, "param_set", json!({"targets": t, "values": {id: {"add": k.said().step_shown((v - v0) as f64)}}}));
                } else {
                    self.send(s, "param_set", json!({"targets": [k.target], "values": {id: pn_model::spoken::show_json(k.said(), &pn_model::params::num(v))}}));
                }
                self.plate = format!("{}  {}", crate::params::param_name(k.def), k.text(v));
            }
        }
        self.warn = false;
    }
    fn keys(&mut self, ui: &Ui, s: &mut Session, g: &Geom, k: &Line, idx: &[usize], grabbed: usize) {
        let rate = g.ax.rate;
        let all = k.keys().to_vec();
        let Some(q) = all.get(grabbed) else { return };
        let at = k.zero + q.t;
        let copy = grammar::makes_copy(mods(ui));
        self.copy = copy;
        (self.act, self.named) = (Some(if copy { "keys.copy" } else { "keys.move" }), crate::params::param_name(k.def));
        let df = self.travel(ui, s, g, &[(at, 0)], &|_| false);
        let d = rate.from_frame(rate.to_frame_round(at) + df) - rate.from_frame(rate.to_frame_round(at));
        let dy = if self.carry.lock == Some(true) || !k.scalar() { 0.0 } else { self.carry.dy };
        let v0 = q.v[0];
        let dv = if k.scalar() { k.moved(v0, dy) - v0 } else { 0.0 };
        let dec = 10f32.powi(if k.def.unit == "dB" { 1 } else { pn_ui::core::value::decimals_for(k.def.smin, k.def.smax) as i32 });
        let dv = if dv == 0.0 { 0.0 } else { ((v0 + dv) * dec).round() / dec - v0 };
        let mut keep: Vec<Keyframe> = all.iter().enumerate().filter(|(i, _)| copy || !idx.contains(i)).map(|x| *x.1).collect();
        let mut sel = vec![];
        for i in idx {
            let Some(mut n) = all.get(*i).copied() else { continue };
            n.t = (k.zero + n.t + d).clamp(k.from, k.to) - k.zero;
            n.v[0] = (n.v[0] + dv).clamp(k.def.min, k.def.max);
            keep.retain(|x| x.t != n.t);
            sel.push(n.t);
            keep.push(n);
        }
        keep.sort_by_key(|x| x.t);
        if d.0 == 0 && dv == 0.0 {
            self.rest(s);
        } else if k.set.split(k.def.id) {
            // every axis that has one there, with its own way on
            let edits: Vec<Value> = idx.iter().filter_map(|i| all.get(*i)).zip(&sel).map(|(q, t)| json!({"target": k.target, "param": k.def.id, "at": (k.zero + q.t).secs(), "to": (k.zero + *t).secs(), "copy": copy})).collect();
            self.send(s, "keyframe", json!({"op": "edit", "edits": edits}));
        } else {
            self.send(s, "param_set", json!({"targets": [k.target], "values": {k.def.id: keys_json(k, &keep)}}));
        }
        let addr: Arc<str> = k.addr().as_str().into();
        let objs: Vec<Obj> = sel.into_iter().map(|t| Obj::Key(addr.clone(), t)).collect();
        s.sub.lead = objs.first().cloned();
        s.sub.set(objs);
        let v = if k.scalar() { format!("  {}", k.text(v0 + dv)) } else { String::new() };
        self.plate = format!("{}  {}{v}", delta_text(rate, df), timecode(&self.base, (at + d).clamp(k.from, k.to)));
    }
    // -------------------------------------------------------------- move
    fn move_clips(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, grabbed: Id, kind: TrackKind, index: usize, moved: &[Moved]) {
        let rate = g.ax.rate;
        let m = mods(ui);
        let Some(me) = moved.iter().find(|x| x.c.id == grabbed).cloned() else { return };
        let first = moved.iter().map(|x| x.c.start).min().unwrap_or_default();
        let last = moved.iter().map(|x| x.c.end()).max().unwrap_or_default();
        let track = g.lanes.iter().find(|l| l.kind == kind && l.index == index).map_or(0, |l| l.id);
        let mut bases = vec![(me.c.start, track), (me.c.end(), track)];
        if first != me.c.start {
            bases.push((first, track));
        }
        if last != me.c.end() {
            bases.push((last, track));
        }
        self.copy = grammar::makes_copy(m);
        let df = self.travel(ui, s, g, &bases, &|i| moved.iter().any(|x| x.c.id == i));
        let df = df.max(-rate.to_frame_round(first));
        self.df = df;
        // the track under the pointer
        let count = self.base.list(kind).len();
        let p = ui.input.mouse;
        // (one that is seen; beyond the edge of those that are it is the last of them, until they are scrolled)
        let part = g.part(kind);
        let y = if kind == TrackKind::Audio { p.y.min(part.b() - 1.0) } else { p.y.max(part.y) };
        let lane = g.lanes.iter().find(|l| l.kind == kind && y >= l.r.y && y < l.r.b() && y >= part.y && y < part.b());
        let locked_axis = self.carry.lock == Some(true);
        if !locked_axis {
            if let Some(l) = lane {
                self.dtrack = l.index as i32 - index as i32;
            } else if kind == TrackKind::Video && p.y < g.top && p.y >= g.video.y - 40.0 && g.top >= part.y - 0.5 || kind == TrackKind::Audio && p.y >= g.bottom && g.bottom <= part.b() + 0.5 {
                self.dtrack = count as i32 - index as i32;
            }
        }
        let lowest = moved.iter().filter(|x| x.kind == kind && x.explicit).map(|x| x.index).min().unwrap_or(0) as i32;
        self.dtrack = self.dtrack.max(-lowest);
        let highest = moved.iter().filter(|x| x.kind == kind && x.explicit).map(|x| x.index).max().unwrap_or(0) as i32;
        self.new_track = highest + self.dtrack >= count as i32;
        let to = lane.filter(|_| !locked_axis);
        self.insert = to.is_some_and(|l| l.insert_band(y)) && !self.new_track;
        if df == 0 && self.dtrack == 0 && !self.copy {
            (self.insert, self.between) = (false, false);
            self.rest(s);
        } else {
            let ids: Vec<String> = moved.iter().filter(|x| x.explicit).map(|x| clip_addr(x.c.id)).collect();
            let mode = if self.insert { "insert" } else { "overwrite" };
            let op = if self.copy { "duplicate" } else { "move" };
            // (on a storyline without gaps clips go between others and cover nothing)
            self.between = self.base.gapless && !self.insert && kind == TrackKind::Video && lowest + self.dtrack == 0;
            self.insert |= self.between;
            self.send(s, "edit", json!({"op": op, "clips": ids, "dt": frames(df), "dtrack": self.dtrack, "mode": mode, "linked": s.toggles.linked && !self.unlinked}));
        }
        let start = rate.from_frame(rate.to_frame_round(me.c.start) + df);
        let mut text = format!("{}{}  {}", if self.copy { "+ " } else { "" }, delta_text(rate, df), timecode(&self.base, start));
        if self.dtrack != 0 {
            let name = |i: i32| format!("{}{}", super::geom::letter(kind), i + 1);
            let to = index as i32 + self.dtrack;
            text += "  ";
            text += &if self.new_track && to >= count as i32 { trf("tl.on_new_track", &[("t", &name(to))]) } else { format!("{} → {}", name(index as i32), name(to)) };
        }
        if self.err.is_none() {
            let c = self.consequences(s, g, moved);
            if !c.is_empty() {
                text += "  ";
                text += &c;
            }
        }
        self.plate = text;
    }
    /// What the move does to other clips, in words (G-36, G-84, G-97).
    fn consequences(&self, s: &Session, g: &Geom, moved: &[Moved]) -> String {
        if self.insert {
            let Some(now) = s.seq() else { return String::new() };
            let made: HashSet<Id> = if self.copy { self.made().into_iter().collect() } else { HashSet::new() };
            let own = |i: Id| made.contains(&i) || !self.copy && moved.iter().any(|m| m.c.id == i);
            let m = ripple::moves(&self.base, now, &own, Some(g)).stayed(&self.out).text();
            return if m.is_empty() { tr("tl.insert").text.into() } else { format!("{}  {m}", tr("tl.insert")) };
        }
        let v = self.covered(moved);
        let tracks: HashSet<Id> = v.iter().map(|x| x.0).collect();
        ripple::covers(v.len(), tracks.len())
    }
    /// Ghost of every moved clip: the clip, its new track index and start.
    pub fn ghosts(&self) -> Vec<(Moved, i32, Time)> {
        let What::Move { moved, .. } = &self.what else { return vec![] };
        let rate = self.base.rate;
        let offset = |k: TrackKind| if moved.iter().any(|m| m.explicit && m.kind == k) { self.dtrack } else { 0 };
        moved.iter().map(|m| (m.clone(), m.index as i32 + offset(m.kind), rate.from_frame(rate.to_frame_round(m.c.start) + self.df))).collect()
    }
    /// Parts of clips that stay where they are and would be covered: (track, from, to).
    pub fn covered(&self, moved: &[Moved]) -> Vec<(Id, Time, Time)> {
        let mut out = vec![];
        // (what is connected in a gapless timeline lies beside others, not over them)
        if self.base.gapless {
            return out;
        }
        for (m, index, start) in self.ghosts() {
            let Some(t) = usize::try_from(index).ok().and_then(|i| self.base.list(m.kind).get(i)) else { continue };
            let (a, b) = (start, start + m.c.dur);
            for c in &t.clips[t.lower_bound(a)..] {
                if c.start >= b {
                    break;
                }
                if self.copy || !moved.iter().any(|x| x.c.id == c.id) {
                    out.push((t.id, c.start.max(a), c.end().min(b)));
                }
            }
        }
        out
    }
    // -------------------------------------------------------------- trim display
    fn two_up(&self, s: &mut Session, clip: Id, edge: Edge) {
        let Some(q) = s.seq().cloned() else { return };
        s.trim = edge_view(&q, clip, edge, self.applied);
    }
    fn four_up(&self, s: &mut Session, clip: Id, slip: bool) {
        let Some(q) = s.seq().cloned() else { return };
        let Some((t, i, c)) = q.find(clip) else { return };
        let fd = q.rate.frame_dur();
        let pic = |c: &Clip, at: Time| TrimPicture { clip: c.id, src: c.source_time(at), caption: timecode(&q, at) };
        let mut v = vec![];
        v.extend(t.adjacent_prev(i).map(|c| pic(c, c.end() - fd)));
        v.push(pic(c, c.start));
        v.push(pic(c, c.end() - fd));
        v.extend(t.adjacent_next(i).map(|c| pic(c, c.start)));
        let _ = slip;
        s.trim = Some(TrimView { pictures: v, delta: self.applied, edit: None });
    }
}
/// Last outgoing and first incoming frame of an edge.
pub fn edge_view(q: &Sequence, clip: Id, edge: Edge, delta: i64) -> Option<TrimView> {
    let (t, i, c) = q.find(clip)?;
    if t.kind != TrackKind::Video {
        return None;
    }
    let fd = q.rate.frame_dur();
    let pic = |c: &Clip, at: Time| TrimPicture { clip: c.id, src: c.source_time(at), caption: timecode(q, at) };
    let (l, r) = if edge == Edge::Head { (t.adjacent_prev(i), Some(c)) } else { (Some(c), t.adjacent_next(i)) };
    let mut v = vec![];
    v.extend(l.map(|c| pic(c, c.end() - fd)));
    v.extend(r.map(|c| pic(c, c.start)));
    Some(TrimView { pictures: v, delta, edit: Some(TrimEdit { left: l.map(|c| c.id), right: r.map(|c| c.id) }) })
}
fn auto_lane(g: &Geom, track: Id, param: usize) -> Option<(Lane, Rect)> {
    let l = g.lanes.iter().find(|l| l.id == track)?;
    let r = l.auto.iter().find(|a| a.0 == param)?.1;
    Some((l.clone(), r))
}
/// The stretch between two keyframes at an object time.
pub fn segment(k: &Line, t: Time) -> Option<usize> {
    let keys = k.keys();
    if keys.is_empty() {
        return None;
    }
    let i = keys.partition_point(|q| q.t <= t);
    Some(i.saturating_sub(1))
}
/// Timecode of the first picture of a clip in its media (G-76).
pub fn source_timecode(p: &Project, c: &Clip) -> String {
    let Some(m) = p.media.get(&c.media) else { return String::new() };
    let r = m.info.video.first().map_or(FrameRate::default(), |v| v.rate);
    r.timecode(r.to_frame_round(c.src_in) + m.info.start_tc.unwrap_or(0), m.info.drop_frame).replace('-', "−")
}
/// Clips that are linked to those of a drag.
fn kin(q: &Sequence, w: &What) -> HashSet<Id> {
    let of: Vec<Id> = match w {
        What::Trim { clip, .. } | What::Slip { clip } | What::Slide { clip } | What::Speed { clip, .. } => vec![*clip],
        What::Roll { left, right } => vec![*left, *right],
        _ => return HashSet::new(),
    };
    let links: Vec<Id> = of.iter().filter_map(|i| q.clip(*i)).map(|c| c.link).filter(|l| *l != 0).collect();
    if links.is_empty() {
        return HashSet::new();
    }
    q.tracks().flat_map(|t| t.clips.iter()).filter(|c| links.contains(&c.link) && !of.contains(&c.id)).map(|c| c.id).collect()
}
pub fn timecode(s: &Sequence, t: Time) -> String {
    s.rate.timecode(s.rate.to_frame_round(t + s.start_tc), s.drop_frame).replace('-', "−")
}
/// Named clips and, when linked, their partners on unlocked tracks.
pub fn moved_set(seq: &Sequence, ids: &[Id], linked: bool) -> Vec<Moved> {
    let want: HashSet<Id> = ids.iter().copied().collect();
    let mut links: HashSet<Id> = HashSet::new();
    let mut out = vec![];
    let each = |f: &mut dyn FnMut(TrackKind, usize, &TrackRef, &ClipRef)| {
        for k in [TrackKind::Video, TrackKind::Audio, TrackKind::Subtitle] {
            for (i, t) in seq.list(k).iter().enumerate() {
                for c in &t.clips {
                    f(k, i, t, c);
                }
            }
        }
    };
    each(&mut |k, i, _, c| {
        if want.contains(&c.id) {
            if c.link != 0 {
                links.insert(c.link);
            }
            out.push(Moved { c: c.clone(), kind: k, index: i, explicit: true });
        }
    });
    if linked && !links.is_empty() {
        each(&mut |k, i, t, c| {
            if !t.locked && c.link != 0 && links.contains(&c.link) && !want.contains(&c.id) {
                out.push(Moved { c: c.clone(), kind: k, index: i, explicit: false });
            }
        });
    }
    out
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn texts() {
        let r = FrameRate::new(24, 1);
        assert_eq!(delta_text(r, 12), "+00:12");
        assert_eq!(delta_text(r, -24 * 61 - 3), "−01:01:03");
        assert_eq!(delta_text(r, 24 * 3600), "+01:00:00:00");
        let q = Sequence { rate: r, ..Default::default() };
        assert_eq!(dur_text(&q, r.from_frame(24 * 200 + 5)), "00:03:20:05");
        let q = Sequence { rate: FrameRate::new(30000, 1001), drop_frame: true, ..Default::default() };
        assert_eq!(dur_text(&q, q.rate.from_frame(1800)), "00:01:00;02");
    }
}
