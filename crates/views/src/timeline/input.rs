//! The pointer on the tracks (GT-2, GT-4, GT-5): one surface for everything, so that thousands of clips cost nothing. The meaning of a press is
//! decided when it happens, by what is under it.
use super::Timeline;
use super::clip::Cx;
use super::drag::{Drag, What, linked, mods, segment, timecode};
use super::geom::Geom;
use super::hit::{self, Hit, Part, Place, Quasi};
use super::lines;
use super::links::Links;
use super::menu;
use super::prelude::*;
use super::ruler::select;
use super::snap::{Field, Offer, Snap};
use super::solo::Soloed;
use serde_json::json;

#[derive(Clone)]
pub struct Press {
    place: Place,
    /// The object was selected already: the click decides, a drag takes the whole selection.
    pending: Option<(Obj, grammar::SelMode)>,
    /// The press did something by itself (blade).
    done: bool,
    plain: bool,
}
/// Rubber band, attached to the content.
pub struct Band {
    frame: f64,
    y: f32,
    scroll: (f32, f32),
    base: Vec<Obj>,
}
impl Band {
    fn rect(&self, ui: &Ui, s: &Session, g: &Geom) -> Rect {
        let x = g.ax.xf(self.frame);
        let y = if self.y < g.divider.cy() { self.y + s.tl.scroll_video - self.scroll.0 } else { self.y - (s.tl.scroll_audio - self.scroll.1) };
        Rect::from_points(vec2(x, y), ui.input.mouse)
    }
}
/// What every painting and hit-testing function of a pass reads.
pub fn make_cx<'a>(links: &'a Links, speed: &'a HashSet<Id>, soloed: &'a Soloed, keys: &'a super::keyrows::KeyRows, hover: Option<Id>, s: &'a Session, seq: &'a SequenceRef, g: &'a Geom) -> Cx<'a> {
    let picked = s.picked();
    let owner = s.sub.lead.as_ref().or(s.sel.lead.as_ref()).and_then(|o| match o {
        Obj::Cut(i, _) | Obj::Transition(i, _) | Obj::Node(i, _) | Obj::Fx(i, _) | Obj::Version(i, _) => Some(*i),
        Obj::Param(a) | Obj::Key(a, _) => match owner_of(a) {
            Some(Obj::Clip(i) | Obj::Node(i, _)) => Some(i),
            _ => None,
        },
        _ => None,
    });
    Cx { s, p: &s.f.p, seq, g, links, picked, owner, hover, speed, busy: None, opened: &[], soloed, keys, keys_live: keys.input.drag.is_some() }
}
/// The time a blade press cuts at: the frame under the pointer, pulled to targets.
pub fn blade_at(ui: &Ui, s: &Session, g: &Geom, seq: &Sequence, h: &Hit) -> (Time, Option<Snap>) {
    let exact = Time((g.ax.frame_at(ui.input.mouse.x) * g.ax.fd) as i64);
    let f = Field { s, seq, g, moving: &|i| i == h.clip, home: &[], playhead: true, keys: &[] };
    let k = if s.toggles.snap && !grammar::careful(mods(ui)) { f.snap(&[Offer { t: exact }], None) } else { None };
    (k.as_ref().map_or(h.t, |k| k.t), k)
}
/// A keyframe is an object: a double-click opens it, its value for typing where it stands (GT-2), on a clip and in the lanes of a track alike.
fn open_key(ui: &mut Ui, s: &mut Session, addr: &str, at: Time) {
    s.place_playhead(at, false);
    ui.choose_subject(addr);
    ui.run("object.edit");
}
/// A line, a fade or the speed is a value: a double-click puts it back (G-31) where it is seen: of a line with keyframes the default is written where it is
/// double-clicked, also when the playhead stands elsewhere (`R` writes at the playhead); on a clip and in the lanes of a track alike.
fn put_back(ui: &mut Ui, s: &mut Session, g: &Geom, addr: &str, line: Option<&lines::Line>) {
    match line.filter(|k| !k.keys().is_empty()) {
        Some(k) => s.reset_at(ui, addr, k.key_time(&g.ax, ui.input.mouse.x)),
        None => ui.run("object.reset"),
    }
}
impl Timeline {
    pub(super) fn cx<'a>(&'a self, s: &'a Session, seq: &'a SequenceRef, g: &'a Geom) -> Cx<'a> {
        make_cx(&self.links, &self.speed, &self.soloed, &self.keyrows, self.hover.clip().map(|h| h.clip), s, seq, g)
    }
    /// Everything between two clips: the tracks from one to the other, the time from one to the other.
    pub(super) fn range(seq: &Sequence, a: &Obj, b: &Obj) -> Vec<Obj> {
        let (Obj::Clip(a), Obj::Clip(b)) = (a, b) else { return vec![b.clone()] };
        let order: Vec<&TrackRef> = seq.subs.iter().rev().chain(seq.video.iter().rev()).chain(&seq.audio).collect();
        let pos = |id: Id| order.iter().position(|t| t.index_of(id).is_some());
        let (Some(ta), Some(tb), Some(ca), Some(cb)) = (pos(*a), pos(*b), seq.clip(*a), seq.clip(*b)) else { return vec![Obj::Clip(*b)] };
        let (t0, t1) = (ca.start.min(cb.start), ca.end().max(cb.end()));
        order[ta.min(tb)..=ta.max(tb)]
            .iter()
            .flat_map(|t| t.clips[t.lower_bound(t0)..].iter().take_while(|c| c.start < t1).filter(|c| c.start >= t0 && c.end() <= t1 || c.id == *a || c.id == *b))
            .map(|c| Obj::Clip(c.id))
            .collect()
    }
    /// One pass of the surface right of the headers.
    pub(super) fn surface(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        let Some(seq) = s.seq().cloned() else { return };
        let area = g.tracks();
        let id = ui.make_id("tracks");
        let o = ui.interact(area, id, Sense::CLICK | Sense::DRAG);
        let mut q = Quasi::now(ui);
        let p = ui.input.mouse;
        if q.focus {
            q.range |= g.lanes.iter().any(|l| l.kind == TrackKind::Audio && l.r.contains(p) && p.y < l.r.cy());
        }
        // what is under the pointer
        let free = ui.over_free(area) && !ui.pointer_busy();
        if free {
            let cx = self.cx(s, &seq, g);
            self.hover = hit::at(&cx, p, q);
        } else if self.press.is_none() && self.drag.is_none() {
            self.hover = Place::None;
        }
        if free {
            self.hover_feedback(ui, s, g, &seq, q);
        }
        if o.pressed {
            self.press(ui, s, g, &seq, q);
        }
        if o.drag_started && o.button == MouseButton::Left {
            self.begin(ui, s, g, o.origin);
        }
        if let Some(d) = self.drag.as_mut().filter(|d| !matches!(d.what, What::Marker { .. })) {
            let cancel = ui.input.take(Mods::NONE, Key::Escape);
            // a quasimode that is released completes the drag (G-55)
            if !cancel && (o.held || o.dragging && o.button == MouseButton::Left && !o.drag_ended || !o.drag_ended && ui.active() == id) && ui.input.released.is_none() {
                d.update(ui, s, g, &self.views);
            } else {
                let mut d = self.drag.take().unwrap();
                let out = d.finish(s, cancel);
                if let Some(why) = d.nothing(out.as_ref()).filter(|_| !cancel) {
                    ui.held_back(why);
                }
                self.after(ui, s, &d, out);
                if cancel {
                    ui.release();
                    self.press = None;
                }
                ui.relayout();
            }
        }
        // what cannot be pulled says why, at the hand (G-20)
        if o.dragging && self.drag.is_none() {
            let why = match self.press.as_ref().map(|p| &p.place) {
                Some(Place::Clip(h)) if h.part == Part::SpeedLane => Some(if g.lanes[h.lane].track.locked { "tl.locked" } else { "tl.why_speed_lane" }),
                Some(Place::Auto { lane, on_line, key, .. }) if g.lanes.get(*lane).is_some_and(|l| l.track.locked) && (*on_line || key.is_some() || grammar::makes_copy(mods(ui))) => Some("tl.locked"),
                _ => None,
            };
            if let Some(w) = why {
                ui.drag_plate(tr(w).text, true);
            }
        }
        self.banding(ui, s, g, &seq, &o);
        self.ranging(ui, s, g, &seq, &o);
        // what is chosen by hand takes its place; Esc lets it go
        if s.tl.range.is_some() && (crate::verbs::range::current(s).is_none() || ui.input.take(Mods::NONE, Key::Escape)) {
            s.tl.range = None;
            ui.repaint();
        }
        if o.clicked {
            self.click(ui, s, g, &seq, &o);
        }
        if o.right_clicked {
            self.right(ui, s, g, &seq, q);
        }
        if !o.held && !o.dragging {
            self.press = None;
        }
    }
    fn hover_feedback(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, q: Quasi) {
        if q.range {
            ui.cursor(Cursor::Crosshair);
            ui.set_hint(tr(if q.focus { "range.focus_hint" } else { "range.hint" }).text);
            return;
        }
        if q.focus {
            ui.set_hint(tr("range.focus_hint").text);
        }
        match &self.hover {
            Place::Clip(h) => {
                let l = &g.lanes[h.lane];
                if let Some(c) = hit::cursor(&h.part, q, l.track.locked) {
                    ui.cursor(c);
                }
                let name = seq.clip(h.clip).map(|c| crate::objects::clip_name(c).to_string()).unwrap_or_default();
                let hint = tr(match h.part {
                    _ if l.track.locked => "tl.locked",
                    _ if q.blade => "tl.hint_blade",
                    Part::Body => "tl.hint_clip",
                    Part::Trim { ripple: false, .. } => "tl.hint_trim",
                    Part::Trim { ripple: true, .. } => "tl.hint_ripple",
                    Part::Roll => "tl.hint_roll",
                    Part::Slip => "tl.hint_slip",
                    Part::Slide => "tl.hint_slide",
                    Part::Fade { .. } => "tl.hint_fade",
                    Part::FadeLine { .. } => "tl.hint_fade_line",
                    Part::Line => "tl.hint_line",
                    Part::Key(_) => "tl.hint_key",
                    Part::Speed(_) => "tl.hint_speed",
                    Part::SpeedLane => "tl.hint_speed_lane",
                    Part::TransFrom | Part::TransTo => "tl.hint_trans_dur",
                    Part::TransBody => "tl.hint_trans",
                    Part::Marker(_) => "tl.hint_marker",
                    Part::Warp(_) => "tl.hint_warp",
                });
                ui.set_hint(&format!("{name} · {hint}"));
                if h.part == Part::SpeedLane && !l.track.locked && grammar::makes_copy(mods(ui)) {
                    ui.cursor(Cursor::Crosshair);
                }
                if let Part::Line = h.part {
                    if let Some(c) = seq.clip(h.clip) {
                        if let Some(k) = lines::of(s, seq, l, c, h.parts.body) {
                            self.line_feedback(ui, s, g, &name, &k, l.track.locked);
                            let v = k.value(Time((g.ax.frame_at(ui.input.mouse.x) * g.ax.fd) as i64));
                            ui.drag_plate(&format!("{}  {}", crate::params::param_name(k.def), k.text(v)), false);
                        }
                    }
                }
                // tooltip of what the clip does not show by itself
                if matches!(h.part, Part::Body) && !q.blade && !ui.any_popup() && !ui.editing_text() {
                    let mut fake = Response::new(ui.id_of(("tip", h.clip)), h.r);
                    fake.hovered = true;
                    if let Some(c) = seq.clip(h.clip) {
                        let off = self.links.offset(c, l.kind, seq.rate);
                        let mut sub = format!("{} – {}  {}", timecode(seq, c.start), timecode(seq, c.end()), super::drag::dur_text(seq, c.dur));
                        if off != 0 {
                            sub += &format!("\n{}", trf("tl.out_of_sync", &[("n", &off.abs().to_string())]));
                        }
                        let what = tr(if l.kind == TrackKind::Audio { "tl.split_picture" } else { "tl.split_sound" }).text;
                        for (key, x) in ["tl.split_before", "tl.split_behind"].into_iter().zip(self.links.split(c, l.kind, seq.rate)) {
                            if let Some((a, b)) = x {
                                sub += &format!("\n{}", trf(key, &[("n", &seq.rate.to_frame_round(b - a).to_string()), ("what", what)]));
                            }
                        }
                        if let Some(x) = self.vis.iter().find(|v| v.c.id == h.clip).and_then(|v| v.health.as_ref()) {
                            sub += &format!("\n{}", super::health::words(x));
                        }
                        if super::clip::offline(&s.f.p, c) {
                            sub += &format!("\n{}", tr("tl.offline"));
                        }
                        if let Some(lb) = super::clip::label(c.label) {
                            sub += &format!("\n{}", pick(lb.en, lb.zh));
                        }
                        ui.tooltip(&fake, &name, None, Some(&sub));
                    }
                }
            }
            Place::Gap { .. } => {
                let edge = {
                    let cx = self.cx(s, seq, g);
                    hit::gap_edge(&cx, &self.hover, ui.input.mouse)
                };
                if let Some((_, head)) = edge {
                    ui.cursor(if head { Cursor::Icon("ripple", 8.25, 12.0) } else { Cursor::Icon("ripple_in", 15.75, 12.0) });
                }
                ui.set_hint(tr(if edge.is_some() { "tl.hint_gap_edge" } else { "tl.hint_gap" }).text)
            }
            Place::Auto { lane, row, key, on_line, .. } => {
                let l = &g.lanes[*lane];
                let (param, r) = l.auto[*row];
                let k = lines::of_track(l, &l.track, param, r, seq.duration().max(Time::SECOND));
                let name = format!("{} · {}", seq.track_label(l.id), crate::params::param_name(k.def));
                if key.is_some() {
                    ui.cursor(if l.track.locked { Cursor::NotAllowed } else { Cursor::Pointer });
                    ui.set_hint(&format!("{name} · {}", tr(if l.track.locked { "tl.locked" } else { "tl.hint_key" })));
                } else if *on_line {
                    self.line_feedback(ui, s, g, &name, &k, l.track.locked);
                    let v = k.value(Time((g.ax.frame_at(ui.input.mouse.x) * g.ax.fd) as i64));
                    ui.drag_plate(&format!("{}  {}", crate::params::param_name(k.def), k.text(v)), false);
                } else {
                    ui.set_hint(&format!("{name} · {}", tr(if l.track.locked { "tl.locked" } else { "tl.hint_lane" })));
                }
            }
            _ => {}
        }
        if let Some(t) = self.hover.time() {
            if crate::browser::card::skims(ui, s) && !s.f.playing && !q.blade {
                s.skim = Some(t);
                self.skimming = true;
            }
        }
    }
    /// Cursor and words over a line of values: one with keyframes gives one (both axes), one without is the value itself.
    fn line_feedback(&self, ui: &mut Ui, s: &Session, g: &Geom, name: &str, k: &lines::Line, locked: bool) {
        let keyed = !k.keys().is_empty() && k.scalar();
        // a stretch between two chosen keyframes moves as one
        let t = Time((g.ax.frame_at(ui.input.mouse.x) * g.ax.fd) as i64);
        let one = keyed && segment(k, k.local(t)).is_some_and(|i| super::pull::stretch_chosen(s, k, i));
        ui.cursor(if locked { Cursor::NotAllowed } else if keyed && !one { Cursor::Crosshair } else { Cursor::ResizeV });
        ui.set_hint(&format!("{name} · {}", tr(if locked { "tl.locked" } else if one { "tl.hint_stretch" } else if keyed { "ui.line_hint" } else { "tl.hint_line" })));
    }
    fn press(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, q: Quasi) {
        let place = {
            let cx = self.cx(s, seq, g);
            hit::at(&cx, ui.input.mouse, q)
        };
        let mode = grammar::select_mode(mods(ui));
        let mut press = Press { place: place.clone(), pending: None, done: false, plain: mode == grammar::SelMode::Replace };
        if q != Quasi::default() {
            // its release is no tap any more (G-56)
            ui.use_quasimode();
        }
        // a press on anything else chooses something else
        s.tl.range = None;
        if q.range {
            self.range_from = Some(Band { frame: g.ax.frame_at(ui.input.mouse.x), y: ui.input.mouse.y, scroll: (s.tl.scroll_video, s.tl.scroll_audio), base: vec![] });
            press.done = true;
            self.press = Some(press);
            return;
        }
        if let (Place::Clip(h), Some(id)) = (&place, self.keyrows.badge_at(ui.input.mouse)) {
            // the badge is a button: the press selects nothing
            if h.clip == id && q == Quasi::default() {
                self.keyrows.armed = Some(id);
                self.press = Some(press);
                return;
            }
        }
        if let Place::Clip(h) = &place {
            if q.blade {
                self.blade(ui, s, g, h);
                press.done = true;
            } else {
                press.pending = Timeline::pressed_on(s, seq, h, mode);
            }
            ui.relayout();
        }
        self.press = Some(press);
    }
    /// What a press on the body of a clip selects; what is left for its release.
    pub(super) fn pressed_on(s: &mut Session, seq: &SequenceRef, h: &hit::Hit, mode: grammar::SelMode) -> Option<(Obj, grammar::SelMode)> {
        if !matches!(h.part, Part::Body | Part::Slip | Part::Slide) {
            return None;
        }
        let o = Obj::Clip(h.clip);
        match (mode, s.sel.contains(&o)) {
            (grammar::SelMode::Replace | grammar::SelMode::Toggle, true) => {
                s.sel.lead = Some(o.clone());
                return Some((o, mode));
            }
            (grammar::SelMode::Replace, false) => {
                s.held = false;
                s.sel.replace(o);
                s.sub.clear();
            }
            _ => {
                let seq = seq.clone();
                s.sel.click(o, mode, &move |a, b| Timeline::range(&seq, a, b));
                s.hold();
            }
        }
        None
    }
    /// The drag threshold was passed.
    fn begin(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, origin: Vec2) {
        let Some(p) = self.press.clone().filter(|p| !p.done) else { return };
        match &p.place {
            Place::Clip(h) => {
                let Some(seq) = s.seq().cloned() else { return };
                // a drag from the badge is one of the clip: only a click presses the button
                if self.keyrows.armed.take().is_some() {
                    Timeline::pressed_on(s, &seq, h, grammar::select_mode(mods(ui)));
                }
                // dragged is chosen, also when it only followed until now
                s.choose_clip();
                // a drag selects what it drags and leaves the playhead alone (G-19)
                match h.part {
                    // several chosen cuts are dragged as they are chosen
                    Part::Trim { .. } | Part::Roll if !super::drag::along(s, &seq, h).is_empty() => {}
                    Part::Trim { .. } => self.subject(s, h.clip),
                    // the clip on the pointer's side of the cut
                    Part::Roll => self.subject(s, if origin.x < h.r.x { h.left } else { h.clip }),
                    Part::SpeedLane => {}
                    Part::Fade { .. } | Part::FadeLine { .. } | Part::Line | Part::Key(_) | Part::Speed(_) => {
                        // a stretch whose ends are selected is dragged as what is selected
                        let chosen = h.part == Part::Line && self.stretch_chosen(s, g, &seq, h, origin);
                        self.take(s, h.clip);
                        if let Some(a) = self.param_addr(s, g, &seq, h) {
                            if !matches!(h.part, Part::Key(_)) && !chosen {
                                s.set_sub(Obj::Param(a.as_str().into()));
                                ui.set_subject(&a);
                            }
                        }
                    }
                    Part::TransBody | Part::TransFrom | Part::TransTo => {
                        if let Some(x) = &h.trans {
                            select(s, x.obj());
                        }
                    }
                    Part::Body | Part::Slip | Part::Slide | Part::Warp(_) => s.sub.clear(),
                    Part::Marker(id) => select(s, Obj::Marker(id)),
                }
                if matches!(h.part, Part::Body) && grammar::careful(mods(ui)) && s.sel.is_empty() {
                    return;
                }
                self.drag = Drag::start(s, g, h, origin);
                if let Some(d) = &mut self.drag {
                    d.makes = grammar::makes_copy(mods(ui));
                }
                self.press = Some(Press { pending: None, ..p });
            }
            Place::Auto { lane, row, key, on_line, t } => {
                let l = &g.lanes[*lane];
                let (param, r) = l.auto[*row];
                let k = lines::of_track(l, &l.track, param, r, s.seq().map(|q| q.duration()).unwrap_or_default());
                let addr = k.addr();
                // on a locked track nothing is dragged, and no rubber band is meant either
                if l.track.locked && (*on_line || key.is_some() || grammar::makes_copy(mods(ui))) {
                    return;
                }
                let what = match key {
                    Some(i) => {
                        let mut keys: Vec<usize> = k.keys().iter().enumerate().filter(|(_, q)| s.sub.contains(&Obj::Key(addr.as_str().into(), q.t))).map(|x| x.0).collect();
                        if !keys.contains(i) {
                            keys = vec![*i];
                        }
                        Some(What::AutoKey { track: l.id, param, keys, grabbed: *i })
                    }
                    None if *on_line => Some(What::AutoLine { track: l.id, param, seg: segment(&k, *t), at: Time((g.ax.frame_at(origin.x) * g.ax.fd) as i64), from: None }),
                    // ⌥ beside the line: a new keyframe from where it was pressed
                    None if grammar::makes_copy(mods(ui)) && k.scalar() => {
                        Some(What::AutoLine { track: l.id, param, seg: None, at: Time((g.ax.frame_at(origin.x) * g.ax.fd) as i64), from: Some(k.at_y(origin.y)) })
                    }
                    None => None,
                };
                match what {
                    Some(w) => {
                        let stretch = matches!(&w, What::AutoLine { seg: Some(i), .. } if super::pull::stretch_chosen(s, &k, *i));
                        if !stretch {
                            s.set_sub(Obj::Param(addr.as_str().into()));
                        }
                        self.drag = Drag::new(s, g, w, origin);
                        if let Some(d) = &mut self.drag {
                            d.makes = grammar::makes_copy(mods(ui));
                        }
                    }
                    None => self.start_band(ui, s, g, origin),
                }
            }
            Place::Gap { .. } => {
                let edge = s.seq().cloned().and_then(|q| hit::gap_edge(&self.cx(s, &q, g), &p.place, origin));
                match edge {
                    Some((gap, head)) => {
                        self.drag = Drag::new(s, g, What::Gap { gap, head }, origin);
                        self.press = Some(Press { pending: None, ..p });
                    }
                    None => self.start_band(ui, s, g, origin),
                }
            }
            _ => self.start_band(ui, s, g, origin),
        }
    }
    /// The clip is the subject (G-07): the target unless it is one already, and nothing inside it.
    pub(super) fn subject(&self, s: &mut Session, clip: Id) {
        self.take(s, clip);
        s.sub.clear();
    }
    /// The clip becomes the target unless it is one already.
    fn take(&self, s: &mut Session, clip: Id) {
        if !s.sel.contains(&Obj::Clip(clip)) {
            s.held = false;
            s.sel.replace(Obj::Clip(clip));
            s.sub.clear();
        }
    }
    pub(super) fn param_addr(&self, s: &Session, g: &Geom, seq: &SequenceRef, h: &Hit) -> Option<String> {
        Some(match h.part {
            Part::Fade { out } | Part::FadeLine { out } => format!("clip:{}.{}", h.clip, if out { "fade_out" } else { "fade_in" }),
            Part::Speed(_) | Part::SpeedLane => format!("clip:{}.speed", h.clip),
            Part::Trim { edge, .. } => format!("clip:{}.{}", h.clip, edge.id()),
            _ => lines::of(s, seq, &g.lanes[h.lane], seq.clip(h.clip)?, h.parts.body)?.addr(),
        })
    }
    fn start_band(&mut self, ui: &Ui, s: &Session, g: &Geom, origin: Vec2) {
        let base = if mods(ui).cmd() || mods(ui).shift() { s.sel.to_vec() } else { vec![] };
        self.band = Some(Band { frame: g.ax.frame_at(origin.x), y: origin.y, scroll: (s.tl.scroll_video, s.tl.scroll_audio), base });
    }
    /// A range of time is pulled over tracks: both ends on frames, pulled to edges, every track that is crossed.
    fn ranging(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, o: &Response) {
        let Some(b) = &self.range_from else { return };
        if ui.input.take(Mods::NONE, Key::Escape) {
            self.range_from = None;
            s.tl.range = None;
            ui.release();
            return;
        }
        let r = b.rect(ui, s, g);
        if o.dragging || o.drag_ended {
            let end = |frame: f64| {
                let exact = Time((frame * g.ax.fd) as i64).max(Time::ZERO);
                let f = Field { s, seq, g, moving: &|_| false, home: &[], playhead: true, keys: &[] };
                // (the key has a shift of its own, which is not the careful one)
                let k = if s.toggles.snap { f.snap(&[Offer { t: exact }], None) } else { None };
                seq.rate.snap(k.map_or(exact, |k| k.t))
            };
            let (x, y) = (end(b.frame), end(g.ax.frame_at(ui.input.mouse.x)));
            let tracks: Vec<Id> = g.rows.iter().filter(|(_, _, y, h)| *y < r.b() && y + h > r.y).filter_map(|(k, i, _, _)| seq.list(*k).get(*i)).filter(|t| !t.locked).map(|t| t.id).collect();
            let (from, to) = (x.min(y), x.max(y));
            let range = crate::verbs::range::Range { seq: seq.id, from, to, tracks };
            let some = to > from && !range.tracks.is_empty();
            if some {
                ui.drag_plate(&format!("{} – {}  {}", timecode(seq, from), timecode(seq, to), timecode(seq, to - from)), false);
            }
            crate::verbs::range::choose(s, some.then_some(range));
            ui.repaint();
        }
        if o.drag_ended || !o.held && !o.dragging {
            self.range_from = None;
        }
    }
    fn banding(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, o: &Response) {
        let Some(b) = &self.band else { return };
        if ui.input.take(Mods::NONE, Key::Escape) {
            s.sel.set(b.base.clone());
            self.band = None;
            ui.release();
            return;
        }
        let r = b.rect(ui, s, g);
        let (t0, t1) = (Time((g.ax.frame_at(r.x) * g.ax.fd) as i64), Time((g.ax.frame_at(r.r()) * g.ax.fd) as i64));
        let mut hits = vec![];
        for (k, i, y, h) in &g.rows {
            if *y < r.b() && y + h > r.y {
                let Some(t) = seq.list(*k).get(*i) else { continue };
                hits.extend(t.clips[t.lower_bound(t0)..].iter().take_while(|c| c.start <= t1).map(|c| Obj::Clip(c.id)));
            }
        }
        let mut v: Vec<Obj> = b.base.iter().filter(|x| x.kind() == Kind::Clip).cloned().collect();
        if ui.input.mods.cmd() {
            let set: HashSet<Obj> = hits.iter().cloned().collect();
            let old: HashSet<Obj> = v.iter().cloned().collect();
            v.retain(|x| !set.contains(x));
            v.extend(hits.into_iter().filter(|x| !old.contains(x)));
        } else {
            v.extend(hits);
        }
        s.sel.lead = v.last().cloned();
        s.sel.anchor = v.first().cloned();
        s.sel.set(v);
        s.sub.clear();
        s.held = !s.sel.is_empty();
        let t = ui.theme;
        let area = g.tracks();
        ui.overlay(|ui| {
            ui.draw.push_clip(area);
            ui.draw.rect(r, t.lift(0.06));
            let h = ui.draw.hair();
            ui.draw.dashed_rect(r, h, t.sel_edge.alpha(0.8), 4.0, 3.0, 0.0);
            ui.draw.pop_clip();
        });
        if o.drag_ended || !o.dragging {
            self.band = None;
            if !s.sel.is_empty() {
                s.hold();
            }
        }
    }
    fn click(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, o: &Response) {
        let Some(p) = self.press.take() else { return };
        if let Some(id) = self.keyrows.armed.take() {
            if self.keyrows.badge_at(ui.input.mouse) == Some(id) {
                self.keyrows.toggle_clips(ui, seq, &[id]);
            }
            return;
        }
        if p.done {
            return;
        }
        let mods = mods(ui);
        let mode = grammar::select_mode(mods);
        match &p.place {
            Place::Clip(h) => match h.part {
                Part::Body | Part::Slip | Part::Slide | Part::Warp(_) => {
                    if let Some((k, m)) = p.pending {
                        let seq = seq.clone();
                        s.sel.click(k, m, &move |a, b| Timeline::range(&seq, a, b));
                        if m != grammar::SelMode::Replace {
                            s.hold();
                        }
                    }
                    if p.plain && mode == grammar::SelMode::Replace {
                        // a press on the body is a press on the clip, whatever was worked on in it before (G-07)
                        s.click(Obj::Clip(h.clip), Some(h.t));
                        s.sub.clear();
                        if o.double_clicked {
                            self.open(ui, s, h.clip);
                        }
                    }
                }
                Part::Trim { edge, .. } => self.pick(s, seq, Obj::Cut(h.clip, edge), mode),
                Part::Roll => {
                    self.pick(s, seq, Obj::Cut(h.clip, Edge::Head), mode);
                    s.sel.add(Obj::Cut(h.left, Edge::Tail));
                }
                Part::TransBody | Part::TransFrom | Part::TransTo => {
                    if let Some(x) = &h.trans {
                        self.pick(s, seq, x.obj(), mode);
                        if o.double_clicked {
                            // its first parameter
                            let addr = format!("transition:{}.{}", x.clip, x.edge.id());
                            if let Some(d) = schemas::transition(&x.kind).and_then(|s| s.defs.first()) {
                                ui.choose_subject(&format!("{addr}.{}", d.id));
                            }
                        }
                    }
                }
                Part::Line if grammar::makes_copy(mods) => {
                    // ⌥-click on a path makes a point
                    self.take(s, h.clip);
                    if let Some(c) = seq.clip(h.clip) {
                        if let Some(k) = lines::of(s, seq, &g.lanes[h.lane], c, h.parts.body) {
                            let at = k.key_time(&g.ax, ui.input.mouse.x);
                            let args = json!({"op": "add", "target": k.target, "param": k.def.id, "at": at.secs(), "label": format!("{} · {}", tr("keys.add"), crate::params::param_name(k.def))});
                            let key = Obj::Key(k.addr().as_str().into(), k.local(at));
                            if s.run(ui, "keyframe", args).is_some() {
                                s.set_sub(key);
                            }
                        }
                    }
                }
                Part::Key(i) => {
                    self.take(s, h.clip);
                    if let Some(c) = seq.clip(h.clip) {
                        if let Some(k) = lines::of(s, seq, &g.lanes[h.lane], c, h.parts.body) {
                            if let Some(q) = k.keys().get(i) {
                                let at = k.zero + q.t;
                                self.pick_key(s, &k.addr(), k.keys(), q.t, at, mode);
                                if o.double_clicked {
                                    open_key(ui, s, &k.addr(), at);
                                }
                            }
                        }
                    }
                }
                Part::SpeedLane if grammar::makes_copy(mods) && !g.lanes[h.lane].track.locked => {
                    // ⌥-click on the lane makes a boundary; the picture stays what it is
                    self.take(s, h.clip);
                    crate::verbs::keyframe::speed_point(s, ui, h.clip, h.t);
                }
                Part::Fade { .. } | Part::FadeLine { .. } | Part::Line | Part::Speed(_) | Part::SpeedLane => {
                    self.take(s, h.clip);
                    if let Some(a) = self.param_addr(s, g, seq, h) {
                        s.set_sub(Obj::Param(a.as_str().into()));
                        ui.choose_subject(&a);
                        if o.double_clicked {
                            let line = (h.part == Part::Line).then(|| seq.clip(h.clip).and_then(|c| lines::of(s, seq, &g.lanes[h.lane], c, h.parts.body))).flatten();
                            put_back(ui, s, g, &a, line.as_ref());
                        }
                    }
                }
                Part::Marker(id) => {
                    // as one of the timeline: selected, and the playhead on it
                    let at = crate::marks::find(seq, id).map(|m| m.t);
                    match mode {
                        grammar::SelMode::Replace => s.click(Obj::Marker(id), at),
                        _ => {
                            let all: Vec<Id> = crate::marks::all(seq).iter().map(|m| m.id).collect();
                            s.sel.click(Obj::Marker(id), mode, &|a, b| {
                                let at = |o: &Obj| all.iter().position(|x| *o == Obj::Marker(*x)).unwrap_or(0);
                                all[at(a).min(at(b))..=at(a).max(at(b))].iter().map(|x| Obj::Marker(*x)).collect()
                            });
                            s.hold();
                        }
                    }
                    s.sub.clear();
                    if o.double_clicked {
                        ui.post(crate::verbs::object::OpenMarker(id));
                    }
                }
            },
            Place::Auto { lane, row, key, on_line, .. } => {
                let l = &g.lanes[*lane];
                let (param, r) = l.auto[*row];
                let k = lines::of_track(l, &l.track, param, r, seq.duration());
                let addr = k.addr();
                match key.and_then(|i| k.keys().get(i)) {
                    Some(q) => {
                        select(s, Obj::Track(l.id));
                        self.pick_key(s, &addr, k.keys(), q.t, q.t, mode);
                        if o.double_clicked {
                            open_key(ui, s, &addr, q.t);
                        }
                    }
                    None if grammar::makes_copy(mods) && l.track.locked => {
                        ui.answers(|ui| ui.set_hint(tr("tl.locked").text));
                    }
                    None if grammar::makes_copy(mods) => {
                        let at = k.key_time(&g.ax, ui.input.mouse.x);
                        let mut args = json!({"op": "add", "target": k.target, "param": k.def.id, "at": at.secs(), "label": format!("{} · {}", tr("keys.add"), crate::params::param_name(k.def))});
                        // away from the line: the value under the pointer (G-20)
                        if !on_line && k.scalar() {
                            args["value"] = pn_model::params::num(super::pull::landed(ui, &k, k.at_y(ui.input.mouse.y), 1.0));
                        }
                        if s.run(ui, "keyframe", args).is_some() {
                            s.set_sub(Obj::Key(addr.as_str().into(), k.local(at)));
                        }
                    }
                    None => {
                        select(s, Obj::Track(l.id));
                        s.set_sub(Obj::Param(addr.as_str().into()));
                        ui.choose_subject(&addr);
                        if o.double_clicked && *on_line {
                            put_back(ui, s, g, &addr, Some(&k));
                        }
                    }
                }
            }
            // a gap is a thing (6.6); behind the last clip there is none
            Place::Gap { lane, t, .. } if pn_model::edit::gap_at(seq, g.lanes[*lane].id, *t).is_some() => {
                let Some(x) = pn_model::edit::gap_at(seq, g.lanes[*lane].id, *t) else { return };
                self.pick(s, seq, Obj::Gap(x.track, x.from), mode);
            }
            _ if mode == grammar::SelMode::Replace => {
                // empty space: clears the selection, places nothing
                s.sel.clear();
                s.sub.clear();
                s.held = false;
            }
            _ => {}
        }
        ui.relayout();
    }
    fn pick(&self, s: &mut Session, seq: &SequenceRef, o: Obj, mode: grammar::SelMode) {
        if mode == grammar::SelMode::Replace {
            s.click(o, None);
        } else {
            let seq = seq.clone();
            s.sel.click(o, mode, &move |_, b| {
                let _ = &seq;
                vec![b.clone()]
            });
            s.hold();
        }
        s.sub.clear();
    }
    fn pick_key(&self, s: &mut Session, addr: &str, keys: &[Keyframe], t: Time, at: Time, mode: grammar::SelMode) {
        let a: Arc<str> = addr.into();
        let o = Obj::Key(a.clone(), t);
        if mode == grammar::SelMode::Replace {
            s.set_sub(o);
            if !s.f.playing {
                s.push_back();
                s.place_playhead(at, false);
            }
        } else {
            let all: Vec<Time> = keys.iter().map(|k| k.t).collect();
            s.sub.click(o, mode, &move |x, y| {
                let pos = |o: &Obj| if let Obj::Key(_, t) = o { all.iter().position(|k| k == t).unwrap_or(0) } else { 0 };
                all[pos(x).min(pos(y))..=pos(x).max(pos(y))].iter().map(|t| Obj::Key(a.clone(), *t)).collect()
            });
        }
    }
    fn blade(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, h: &Hit) {
        let Some(seq) = s.seq().cloned() else { return };
        let (t, _) = blade_at(ui, s, g, &seq, h);
        let Some(c) = seq.clip(h.clip) else { return };
        if t <= c.start || t >= c.end() {
            return;
        }
        let label = format!("{} · {}", ui.cmds.label("cut.split"), crate::objects::clip_name(c));
        s.run(ui, "edit", json!({"op": "split", "clips": [format!("clip:{}", h.clip)], "at": format!("{}f", seq.rate.to_frame_round(t)), "linked": linked(ui, s), "label": label}));
    }
    /// Double click: what the clip contains (GT-1).
    pub(super) fn open(&mut self, ui: &mut Ui, s: &mut Session, clip: Id) {
        let Some((kind, c)) = s.seq().and_then(|q| q.find(clip)).map(|f| (f.0.kind, f.2.clone())) else { return };
        match c.kind {
            ClipKind::Compound | ClipKind::Multicam => self.tabs.enter(ui, s, c.sequence),
            ClipKind::Title if kind == TrackKind::Subtitle => self.typing = Some(super::Typing::subtitle(&c)),
            // (the rest as everywhere)
            _ => crate::verbs::object::open_object(s, ui, &Obj::Clip(clip)),
        }
    }
    fn right(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, q: Quasi) {
        let place = {
            let cx = self.cx(s, seq, g);
            hit::at(&cx, ui.input.mouse, q)
        };
        let m = match &place {
            Place::Clip(h) => match h.part {
                Part::TransBody | Part::TransFrom | Part::TransTo => h.trans.as_ref().map(|x| x.obj()),
                Part::Trim { edge, .. } => Some(Obj::Cut(h.clip, edge)),
                Part::Roll => Some(Obj::Cut(h.clip, Edge::Head)),
                Part::Marker(id) => Some(Obj::Marker(id)),
                Part::Key(i) => seq.clip(h.clip).and_then(|c| lines::of(s, seq, &g.lanes[h.lane], c, h.parts.body)).and_then(|k| k.keys().get(i).map(|q| Obj::Key(k.addr().as_str().into(), q.t))),
                _ => Some(Obj::Clip(h.clip)),
            },
            Place::Gap { lane, t, .. } => Some(pn_model::edit::gap_at(seq, g.lanes[*lane].id, *t).map_or(Obj::Track(g.lanes[*lane].id), |x| Obj::Gap(x.track, x.from))),
            Place::Auto { lane, .. } => Some(Obj::Track(g.lanes[*lane].id)),
            _ => None,
        };
        let Some(o) = m else {
            s.sel.clear();
            s.sub.clear();
            self.menu = Some(menu::For { obj: None, gap: None });
            ui.open_context_menu(Timeline::menu_id(ui));
            return;
        };
        // the menu of the thing under the pointer selects it first unless it is in the selection (G-24)
        match &o {
            Obj::Key(..) => {
                if !s.sub.contains(&o) {
                    s.set_sub(o.clone());
                }
            }
            Obj::Track(_) if matches!(place, Place::Gap { .. }) => {}
            _ => {
                s.choose_clip();
                select(s, o.clone());
            }
        }
        let gap = match &place {
            Place::Gap { lane, from, to, .. } => Some(menu::Gap { track: g.lanes[*lane].id, from: *from, to: *to }),
            _ => None,
        };
        self.menu = Some(menu::For { obj: Some(o), gap });
        ui.open_context_menu(Timeline::menu_id(ui));
    }
    pub(super) fn menu_id(ui: &Ui) -> pn_ui::prelude::Id {
        let _ = ui;
        pn_ui::prelude::Id::new("timeline.menu")
    }
    /// The line under a press is a stretch between two selected keyframes.
    fn stretch_chosen(&self, s: &Session, g: &Geom, seq: &SequenceRef, h: &hit::Hit, origin: Vec2) -> bool {
        let Some(c) = seq.clip(h.clip) else { return false };
        let Some(k) = lines::of(s, seq, &g.lanes[h.lane], c, h.parts.body) else { return false };
        let t = Time((g.ax.frame_at(origin.x) * g.ax.fd) as i64);
        segment(&k, k.local(t)).is_some_and(|i| super::pull::stretch_chosen(s, &k, i))
    }
    /// Selection after a drag.
    pub(super) fn after(&mut self, ui: &mut Ui, s: &mut Session, d: &Drag, out: Option<serde_json::Value>) {
        let Some(out) = out else { return };
        // a trim ends with the clip: what comes next is meant for it, not for its edge; several edges stay chosen
        if let (What::Trim { clip, .. } | What::Roll { right: clip, .. }, false) = (&d.what, d.several()) {
            let clip = *clip;
            s.held = false;
            s.sel.replace(Obj::Clip(clip));
            s.sub.clear();
        }
        if let What::Move { .. } = d.what {
            if d.copy {
                // the copies are what was dragged
                let ids: Vec<Id> = out["clips"].as_array().into_iter().flatten().filter_map(pn_commands::id_of).collect();
                let video: Vec<Obj> = ids.iter().filter(|i| s.seq().is_some_and(|q| q.clip(**i).is_some())).map(|i| Obj::Clip(*i)).collect();
                if !video.is_empty() {
                    let n = video.len();
                    s.sel.lead = video.first().cloned();
                    s.sel.anchor = video.first().cloned();
                    s.sel.set(video);
                    s.held = n > 1;
                }
            }
        }
        if let What::Marker { .. } = d.what {
            if d.copy {
                if let Some(id) = out["id"].as_u64() {
                    s.sel.replace(Obj::Marker(id));
                }
            }
        }
        // a handle belongs to its object (G-07)
        if matches!(d.what, What::Fade { .. } | What::Line { .. } | What::Speed { .. } | What::AutoLine { .. }) && !(d.pulled && !out.is_null()) {
            s.sub.clear();
        }
        ui.relayout();
    }
}
