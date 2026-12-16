//! The pointer on keyframe rows (6.14): keyframes are the objects of the one selection (GT-1 to GT-3). A drag moves all selected ones with one
//! command, run again from the state before it at every change.
use super::Timeline;
use super::drag::{Carry, delta_text, mods, timecode};
use super::geom::{Geom, Lane};
use super::keyrows::{KeyRows, Row, Seg, TALL, TrackRows, segs_in};
use super::keyrows_value::{self as values, ALL, LineHit, LinePull, ValueDrag, marks, range, value_of};
use super::prelude::*;
use super::snap::{Field, Offer, Snap};
use serde_json::{Value, json};

/// Keyframes under the pointer: one, or all of a moment in a heading row.
#[derive(Clone)]
pub struct KeyHit {
    pub locked: bool,
    pub keys: Vec<(Obj, Id)>,
    /// Their time on the timeline.
    pub at: Time,
    /// In a tall row: the component of the mark, and what a point of its height is worth.
    pub value: Option<ValueDrag>,
}
#[derive(Clone)]
struct Press {
    hit: Option<KeyHit>,
    /// It was selected already: the click decides, a drag takes the whole selection.
    pending: bool,
    plain: bool,
}
struct DragKey {
    addr: Arc<str>,
    target: String,
    param: &'static str,
    t: Time,
    zero: Time,
    /// Its row (track and place), its definition and its value.
    row: (Id, usize),
    def: &'static ParamDef,
    v: [f32; 4],
    /// The visible part of the clip, for keyframes inside of it.
    room: Option<(Time, Time)>,
}
pub struct KeyDrag {
    keys: Vec<DragKey>,
    grabbed: usize,
    base: SequenceRef,
    carry: Carry,
    targets: Vec<(Time, String)>,
    pub snap: Option<Snap>,
    name: String,
    began: bool,
    copy: bool,
    sent: Option<Value>,
    err: Option<String>,
    pub plate: String,
    /// A tall row: values go along (the component and its range; `keep` decides).
    value: Option<(ValueDrag, (Id, usize))>,
    dv: f32,
    /// The line between two of them is in the hand: in value alone.
    stretch: bool,
    /// A bracket at an end of them is: they get closer together or further apart, counted from the other end.
    scale: Option<Scale>,
}
#[derive(Copy, Clone)]
struct Scale {
    right: bool,
    first: Time,
    last: Time,
}
/// Where the selected keyframes of open rows begin and end, as it was found last.
struct Ends {
    of: (u64, usize, u64),
    first: Time,
    last: Time,
    /// The one that the hand begins with, and its clip.
    hit: KeyHit,
    tracks: Vec<Id>,
}
/// Rubber band, attached to the content.
struct Band {
    frame: f64,
    y: f32,
    scroll: (f32, f32),
    base: Vec<Obj>,
}
#[derive(Default)]
pub struct Input {
    press: Option<Press>,
    pub drag: Option<KeyDrag>,
    band: Option<Band>,
    /// Clip of every parameter whose keyframes were selected here.
    clip_of: HashMap<Arc<str>, Id>,
    /// Something was chosen in a drawer in this pass: it is in view.
    pub own: bool,
    /// A line of a tall row that is being pulled.
    pub pull: Option<LinePull>,
    /// Ranges of rows whose values are being dragged: they stay as they were.
    pub frozen: HashMap<Arc<str>, (f32, f32)>,
    /// The parameter whose menu is open.
    pub menu: Option<Arc<str>>,
    ends: Option<Ends>,
}
impl Input {
    pub fn busy(&self) -> bool {
        self.drag.is_some() || self.band.is_some() || self.pull.is_some()
    }
}
/// Upper edge and height of a row on screen.
pub fn row_rect(l: &Lane, r: &(f32, f32, Row)) -> Rect {
    rect(l.drawer.x, l.drawer.y + r.0 - l.shift, l.drawer.w, r.1)
}
/// Lowest and highest value of the keyframes of a segment.
pub fn range_of(seg: &Seg, comps: usize) -> (f32, f32) {
    let k = &seg.anim().keys;
    k.iter().flat_map(|k| k.v[..comps.min(4)].iter()).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(*v), a.1.max(*v)))
}
/// Height of a value in its row.
pub fn value_y(r: Rect, range: (f32, f32), v: f32) -> f32 {
    let (lo, hi) = range;
    if hi - lo <= f32::EPSILON * hi.abs().max(1.0) {
        return r.cy();
    }
    let pad = if r.h >= TALL { 8.0 } else { 4.0 };
    r.b() - pad - ((v - lo) / (hi - lo)).clamp(-0.2, 1.2) * (r.h - 2.0 * pad)
}
/// Parameter rows that a heading stands for.
pub fn grouped<'a>(rows: &'a TrackRows, group: &'a Row) -> impl Iterator<Item = &'a [Seg]> + 'a {
    let ids: &[usize] = if let Row::Group { ids, .. } = group { ids } else { &[] };
    rows.rows.iter().filter_map(move |r| match &r.2 {
        Row::Param { id, segs, .. } if ids.contains(id) => Some(segs.as_slice()),
        _ => None,
    })
}
const REACH: f32 = 7.0;
/// The keyframes under a point of a drawer.
pub fn hit(rows: &KeyRows, g: &Geom, l: &Lane, p: Vec2) -> Option<KeyHit> {
    let tr = rows.rows(l.id)?;
    let row = tr.at(p.y - l.drawer.y + l.shift)?;
    let r = row_rect(l, row);
    let ax = &g.ax;
    let time = |x: f32| Time((ax.frame_at(x) * ax.fd) as i64);
    let (a, b) = (time(p.x - REACH - 1.0), time(p.x + REACH + 1.0));
    let mut best: Option<(f32, Time)> = None;
    let near = |best: &mut Option<(f32, Time)>, t: Time, y: Option<f32>| -> bool {
        // the nearest; of marks in the same place the one that is drawn over the others
        let dx = (ax.xf(ax.frames(t)) - p.x).abs();
        let dy = y.map_or(0.0, |y| (y - p.y).abs());
        let d = dx.hypot(dy);
        if dx <= REACH && y.is_none_or(|_| dy <= REACH + 2.0) && best.is_none_or(|o| d <= o.0 + 1e-3) {
            *best = Some((d, t));
            return true;
        }
        false
    };
    match &row.2 {
        Row::Param { id, segs, .. } => {
            let d = rows.info(*id).def();
            let mut found = None;
            let mut value = None;
            for s in segs_in(segs, a, b) {
                let rg = range(rows, s, d, r);
                for k in s.anim().keys.iter() {
                    let (t, inside) = s.at(k);
                    if !inside || t < a || t > b {
                        continue;
                    }
                    for (c, y) in marks(r, s, d, rg, k) {
                        if near(&mut best, t, (r.h >= TALL).then_some(y)) {
                            found = Some((s.obj(k.t), s.clip.id));
                            let per = (rg.1 - rg.0).max(1e-9) / (r.h - 16.0).max(1.0);
                            value = (r.h >= TALL).then(|| ValueDrag { comp: c, per_pt: per, limits: (d.min, d.max), from: vec2(ax.xf(ax.frames(t)), y), area: r, keep: grammar::Keep::default() });
                        }
                    }
                }
            }
            Some(KeyHit { locked: l.track.locked, keys: vec![found?], at: best?.1, value })
        }
        group => {
            let half = Time(ax.fd as i64 / 2);
            for segs in grouped(tr, group) {
                for s in segs_in(segs, a, b) {
                    for k in s.anim().keys.iter() {
                        let (t, inside) = s.at(k);
                        if inside && t >= a && t <= b {
                            near(&mut best, t, None);
                        }
                    }
                }
            }
            let at = best?.1;
            let mut keys = vec![];
            for segs in grouped(tr, group) {
                for s in segs_in(segs, at - half, at + half) {
                    keys.extend(s.anim().keys.iter().filter(|k| s.at(k).1 && (s.at(k).0 - at).abs() < half).map(|k| (s.obj(k.t), s.clip.id)));
                }
            }
            Some(KeyHit { locked: l.track.locked, keys, at, value: None })
        }
    }
}
/// The segment and the row under a point.
pub fn seg_at<'a>(rows: &'a KeyRows, g: &Geom, l: &Lane, p: Vec2) -> Option<(usize, Option<&'a Seg>)> {
    let tr = rows.rows(l.id)?;
    let Row::Param { id, segs, .. } = &tr.at(p.y - l.drawer.y + l.shift)?.2 else { return None };
    let t = Time((g.ax.frame_at(p.x) * g.ax.fd) as i64);
    Some((*id, segs_in(segs, t, t + Time(1)).first()))
}
/// Keyframes become the parts of the subject and their clips the target.
fn choose(inp: &mut Input, s: &mut Session, keys: &[(Obj, Id)]) {
    inp.own = true;
    for (o, c) in keys {
        if let Obj::Key(a, _) = o {
            inp.clip_of.insert(a.clone(), *c);
        }
    }
    s.choose_part();
    s.choose_clip();
    let mut clips: Vec<Id> = vec![];
    let mut seen = HashSet::new();
    let of: Vec<Option<Id>> = s.sub.iter().map(|o| if let Obj::Key(a, _) = o { inp.clip_of.get(a).copied() } else { None }).collect();
    for c in of.into_iter().flatten() {
        if seen.insert(c) {
            clips.push(c);
        }
    }
    if !clips.is_empty() && !(s.sel.len() == clips.len() && clips.iter().all(|c| s.sel.contains(&Obj::Clip(*c)))) {
        let v: Vec<Obj> = clips.iter().map(|c| Obj::Clip(*c)).collect();
        s.held = v.len() > 1;
        s.sel.lead = v.last().cloned();
        s.sel.anchor = v.first().cloned();
        s.sel.set(v);
    }
    if let Some(Obj::Key(a, _)) = s.sub.lead.clone() {
        if let Some(c) = inp.clip_of.get(&a) {
            s.sel.lead = Some(Obj::Clip(*c));
        }
    }
    s.remember_path();
}
impl Timeline {
    /// One pass of all drawers.
    pub(super) fn keyrows(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        let Some(seq) = s.seq().cloned() else { return };
        let mut keys = std::mem::take(&mut self.keyrows);
        for l in g.lanes.iter().filter(|l| l.drawer.h > 0.0) {
            let area = l.drawer.intersect(&g.part(l.kind));
            if area.h > 1.0 {
                self.drawer(ui, s, g, &seq, l, area, &mut keys);
            }
        }
        self.key_brackets(ui, s, g, &seq, &mut keys);
        self.key_arms(ui, s, g, &mut keys);
        self.keys_dragged(ui, s, g, &mut keys);
        self.line_pulled(ui, s, g, &mut keys);
        self.keys_banded(ui, s, g, &seq, &mut keys);
        self.keyrows = keys;
        let v = {
            let n = s.sub.len();
            let name = match s.sub.lead.clone() {
                Some(Obj::Key(a, _)) => crate::params::title_of(&a, Some(&seq)),
                _ => String::new(),
            };
            let name = if n > 1 { format!("{name} + {}", n - 1) } else { name };
            let addr = s.sub.lead.as_ref().map(|o| s.addr(o)).unwrap_or_default();
            let m = ui.popup_open(keys_menu()).then(|| crate::keyframes::keys_menu(ui, s, &name, &addr)).flatten();
            m.and_then(|m| ui.context_menu_at(keys_menu(), || m))
        };
        if let Some(v) = v {
            ui.run(&v);
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn drawer(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, l: &Lane, area: Rect, keys: &mut KeyRows) {
        let name = format!("keyrows.{}", l.label());
        let id = ui.make_id(&name);
        let o = ui.interact(area, id, Sense::CLICK | Sense::DRAG);
        let label = ui.cmds.label("keyframe.rows");
        ui.node(id, &name, area, Role::Canvas, &label, |n| {
            n.min_hit = 18.0;
        });
        let p = ui.input.mouse;
        let m = mods(ui);
        let mode = grammar::select_mode(m);
        if o.hovered && !ui.pointer_busy() {
            match hit(keys, g, l, p) {
                Some(h) => {
                    let t = timecode(seq, h.at);
                    if l.track.locked {
                        ui.cursor(Cursor::NotAllowed);
                        ui.set_hint(tr("tl.locked").text);
                    } else {
                        ui.cursor(Cursor::Pointer);
                        ui.set_hint(&format!("{t} · {}", tr("tl.hint_key")));
                    }
                }
                None if values::line_at(keys, g, l, p).is_some() => {
                    // the line of a tall row
                    let h = values::line_at(keys, g, l, p);
                    let one = h.as_ref().is_some_and(|h| values::stretch(s, g, h, p.x).is_some());
                    let n = h.map(|h| keys.info(h.id).name()).unwrap_or("");
                    if l.track.locked {
                        ui.cursor(Cursor::NotAllowed);
                        ui.set_hint(tr("tl.locked").text);
                    } else {
                        ui.cursor(if one { Cursor::ResizeV } else { Cursor::Crosshair });
                        ui.set_hint(&format!("{n} · {}", tr(if one { "tl.hint_stretch" } else { "ui.line_hint" })));
                    }
                }
                None => {
                    if let Some((id, seg)) = seg_at(keys, g, l, p) {
                        let n = keys.info(id).name();
                        // keyframes that were trimmed away are told, also where their number has no room
                        let gone = seg.map(|s| s.gone()).unwrap_or_default();
                        let mut told = String::new();
                        for (n, key) in [(gone.0, "keyrows.before"), (gone.1, "keyrows.after")] {
                            if n > 0 {
                                told += &format!("{} · ", trf(key, &[("n", &n.to_string())]));
                            }
                        }
                        ui.set_hint(&format!("{n} · {told}{}", tr("keyrows.hint")));
                        if !told.is_empty() {
                            ui.tooltip(&o, told.trim_end_matches(" · "), None, None);
                        }
                    }
                }
            }
        }
        if o.pressed {
            let h = hit(keys, g, l, p);
            let mut press = Press { hit: h.clone(), pending: false, plain: mode == grammar::SelMode::Replace };
            if let Some(h) = &h {
                let all = h.keys.iter().all(|k| s.sub.contains(&k.0));
                match mode {
                    grammar::SelMode::Replace if all => press.pending = true,
                    grammar::SelMode::Replace => {
                        s.sub.set(h.keys.iter().map(|k| k.0.clone()).collect::<Vec<_>>());
                        s.sub.lead = h.keys.first().map(|k| k.0.clone());
                        s.sub.anchor = s.sub.lead.clone();
                        choose(&mut keys.input, s, &h.keys);
                    }
                    grammar::SelMode::Toggle if h.keys.len() > 1 => {
                        for (k, _) in &h.keys {
                            if all { s.sub.retain(|o| o != k) } else { s.sub.add(k.clone()) }
                        }
                        choose(&mut keys.input, s, &h.keys);
                    }
                    _ => {
                        let row = in_row(keys, l, p);
                        let list: Vec<Obj> = row.iter().map(|k| k.0.clone()).collect();
                        s.sub.retain(|o| o.kind() == Kind::Key);
                        s.sub.click(h.keys[0].0.clone(), mode, &move |a, b| {
                            let at = |o: &Obj| list.iter().position(|x| x == o);
                            match (at(a), at(b)) {
                                (Some(i), Some(j)) => list[i.min(j)..=i.max(j)].to_vec(),
                                _ => vec![b.clone()],
                            }
                        });
                        choose(&mut keys.input, s, &row);
                    }
                }
            }
            keys.input.press = Some(press);
            ui.relayout();
        }
        if o.drag_started && o.button == MouseButton::Left {
            match keys.input.press.clone().and_then(|p| p.hit) {
                Some(h) if h.locked => {}
                Some(h) => {
                    keys.input.drag = start(s, g, keys, &h, o.origin);
                    freeze(keys);
                }
                // the line of a tall row gives a keyframe
                None if values::line_at(keys, g, l, o.origin).is_some() => {
                    let h = values::line_at(keys, g, l, o.origin);
                    if let Some(h) = h.filter(|h| !h.locked) {
                        // a stretch between two chosen keyframes moves as one
                        let both = values::stretch(s, g, &h, o.origin.x).and_then(|ts| start_stretch(s, g, keys, &h, ts, o.origin));
                        match both {
                            Some(d) => {
                                keys.input.drag = Some(d);
                                freeze(keys);
                            }
                            None => keys.input.pull = LinePull::new(s, keys, g, &h, o.origin, None),
                        }
                        keys.input.own = true;
                    }
                }
                // ⌥ beside it: a new one from where it was pressed
                None if grammar::makes_copy(m) && values::beside(keys, g, l, o.origin).is_some() => {
                    if let Some((h, v)) = values::beside(keys, g, l, o.origin).filter(|h| !h.0.locked) {
                        keys.input.pull = LinePull::new(s, keys, g, &h, o.origin, v);
                        keys.input.own = true;
                    }
                }
                None => {
                    let base = if m.cmd() || m.shift() { s.sub.to_vec() } else { vec![] };
                    keys.input.band = Some(Band { frame: g.ax.frame_at(o.origin.x), y: o.origin.y, scroll: (s.tl.scroll_video, s.tl.scroll_audio), base });
                }
            }
        }
        let on_line = o.dragging && l.track.locked && (values::line_at(keys, g, l, o.origin).is_some() || grammar::makes_copy(m) && values::beside(keys, g, l, o.origin).is_some());
        if o.dragging && l.track.locked && (on_line || keys.input.press.as_ref().is_some_and(|p| p.hit.is_some())) {
            ui.drag_plate(tr("tl.locked").text, true);
        }
        if o.clicked {
            self.row_clicked(ui, s, g, seq, l, &o, keys);
        }
        if o.right_clicked {
            if let Some(h) = hit(keys, g, l, p) {
                if !h.keys.iter().all(|k| s.sub.contains(&k.0)) {
                    s.sub.set(h.keys.iter().map(|k| k.0.clone()).collect::<Vec<_>>());
                    s.sub.lead = h.keys.first().map(|k| k.0.clone());
                    choose(&mut keys.input, s, &h.keys);
                }
                ui.open_context_menu(keys_menu());
            }
        }
        let over = o.hovered && s.sub.iter().any(|o| o.kind() == Kind::Key);
        if over && keys.input.drag.is_none() && ui.input.take(Mods::CMD, Key::Char('a')) {
            let v: Vec<(Obj, Id)> = all_keys(keys, l);
            s.sub.set(v.iter().map(|k| k.0.clone()).collect::<Vec<_>>());
            s.sub.lead = v.last().map(|k| k.0.clone());
            choose(&mut keys.input, s, &v);
            ui.relayout();
        }
        if !o.held && !o.dragging {
            keys.input.press = keys.input.press.take().filter(|_| ui.active() != id && ui.input.any_down());
        }
        // row height: the lower edge of the drawer
        let id = ui.make_id(format!("keyrows.split.{}", l.label()));
        let y = l.drawer.b();
        let part = g.part(l.kind);
        if y > part.y + 5.0 && y <= part.b() + 0.5 {
            let head = if l.kind == TrackKind::Audio { g.audio_head } else { g.video_head };
            let r = rect(head.x, y - 5.0, part.r() - head.x, 5.0);
            let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeV);
            if o.double_clicked {
                keys.own_height(ui, l.id)
            }
            ui.node(id, format!("keyrows.split.{}", l.label()), r, Role::Splitter, tr("keyrows.height").text, |n| n.min_hit = 5.0);
            let pulled = ui.edge(id, r);
            if pulled != 0.0 {
                keys.set_height(ui, l.id, keys.row_height(l.id) + (pulled * 0.2).round().abs().max(1.0) * pulled.signum());
            }
            // (Esc in the middle: as high as before)
            let was = id.child("before");
            if o.pressed || o.drag_started {
                *ui.state::<Option<f32>>(was) = keys.own_height_of(l.id);
            }
            if ui.taken_back(&o) {
                match *ui.state::<Option<f32>>(was) {
                    Some(h) => keys.set_height(ui, l.id, h),
                    None => keys.own_height(ui, l.id),
                }
            } else if o.dragging && o.delta.y != 0.0 {
                let n = keys.rows(l.id).map_or(1, |r| r.rows.iter().filter(|x| matches!(x.2, Row::Param { .. }) && x.1 > 0.0).count()).max(1) as f32;
                let t: &mut f32 = ui.state::<f32>(id);
                *t += if grammar::careful(m) { grammar::FINE } else { 1.0 } * o.delta.y;
                let want = keys.row_height(l.id) + *t / n;
                if (want.round() - keys.row_height(l.id)).abs() >= 1.0 {
                    let used = (want.round() - keys.row_height(l.id)) * n;
                    *ui.state::<f32>(id) -= used;
                    keys.set_height(ui, l.id, want);
                }
                let h = keys.row_height(l.id);
                ui.drag_plate(&trf("tl.points", &[("n", &format!("{h:.0}"))]), false);
            }
            if o.drag_ended || !o.held && !o.dragging {
                *ui.state::<f32>(id) = 0.0;
            }
            if o.hovered || o.held {
                let c = if o.held { ui.theme.accent } else { ui.theme.line_firm };
                let y = ui.draw.snap(y - 1.0);
                ui.overlay(|ui| ui.draw.rect(rect(head.x, y, part.r() - head.x, 1.0), c));
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn row_clicked(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, l: &Lane, o: &Response, keys: &mut KeyRows) {
        let Some(press) = keys.input.press.take() else { return };
        keys.input.own = true;
        let p = ui.input.mouse;
        match press.hit {
            Some(h) if press.plain => {
                if press.pending {
                    s.sub.set(h.keys.iter().map(|k| k.0.clone()).collect::<Vec<_>>());
                    s.sub.lead = h.keys.first().map(|k| k.0.clone());
                    s.sub.anchor = s.sub.lead.clone();
                    choose(&mut keys.input, s, &h.keys);
                }
                if !s.f.playing && s.f.t != h.at {
                    s.push_back();
                    s.place_playhead(h.at, false);
                }
                if o.double_clicked {
                    // a keyframe is an object: a double-click opens it, its value for typing (GT-2)
                    if let Some(Obj::Key(a, _)) = h.keys.first().map(|k| k.0.clone()) {
                        s.place_playhead(h.at, false);
                        ui.type_over(&a);
                    }
                }
            }
            Some(_) => {}
            None => {
                let Some((_, seg)) = seg_at(keys, g, l, p) else { return };
                match seg {
                    Some(seg) => {
                        let (addr, clip) = (seg.anim().addr.clone(), seg.clip.id);
                        if grammar::makes_copy(mods(ui)) && !l.track.locked {
                            // ⌥ on a path makes a point (G-20)
                            let a = seg.anim();
                            let param = a.addr.rsplit('.').next().unwrap_or("").to_string();
                            let label = format!("{} · {}", tr("keys.add"), crate::params::title_of(&addr, Some(seq)));
                            let t = values::key_time(g, seg, p.x);
                            let mut args = json!({"op": "add", "target": a.target, "param": param, "at": t.secs(), "label": label});
                            // in a tall row beside the line: the value under the pointer
                            if values::line_at(keys, g, l, p).is_none() {
                                if let Some((h, Some(x))) = values::beside(keys, g, l, p) {
                                    let d = keys.info(h.id).def();
                                    let v = pn_model::params::value_json(d, &values::with_value(d, seg.value(d, t), h.comp, x));
                                    args["value"] = pn_model::spoken::show_json(pn_model::spoken::of_def(d), &v);
                                }
                            }
                            let key = seg.obj(t - seg.zero());
                            if s.run(ui, "keyframe", args).is_some() {
                                s.sub.replace(key.clone());
                                choose(&mut keys.input, s, &[(key, clip)]);
                            }
                        } else {
                            self.subject(s, clip);
                            s.sel.lead = Some(Obj::Clip(clip));
                            s.choose_clip();
                            s.choose(&addr);
                            ui.choose_subject(&addr);
                        }
                    }
                    None => s.sub.clear(),
                }
            }
        }
        ui.relayout();
    }
    /// Brackets at both ends of several selected keyframes: a pull brings them closer together or further apart (C-35).
    fn key_brackets(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, seq: &SequenceRef, keys: &mut KeyRows) {
        if s.sub.len() < 2 || s.sub.lead.as_ref().or(s.sub.iter().last()).is_none_or(|o| o.kind() != Kind::Key) {
            keys.input.ends = None;
            return;
        }
        // looked for when something changed, not in every frame
        let of = (s.sub.rev(), crate::number::number(seq), keys.rev());
        if keys.input.ends.as_ref().is_none_or(|e| e.of != of) {
            keys.input.ends = ends(s, seq, keys, of);
        }
        let Some((first, last, tracks, hit)) = keys.input.ends.as_ref().filter(|e| e.last > e.first).map(|e| (e.first, e.last, e.tracks.clone(), e.hit.clone())) else { return };
        let t = ui.theme;
        for l in g.lanes.iter().filter(|l| l.drawer.h > 0.0 && tracks.contains(&l.id)) {
            let area = l.drawer.intersect(&g.part(l.kind));
            if area.h <= 8.0 {
                continue;
            }
            ui.draw.push_clip(area);
            for (right, at) in [(false, first), (true, last)] {
                let x = g.ax.xf(g.ax.frames(at)) + if right { 8.0 } else { -8.0 };
                let r = rect(x - 5.0, area.y, 10.0, area.h);
                let name = format!("keyrows.{}.{}", if right { "stretchRight" } else { "stretchLeft" }, l.label());
                let id = ui.make_id(&name);
                // a keyframe beside it goes before it
                let free = ui.active() == id || self::hit(keys, g, l, ui.input.mouse).is_none();
                let o = free.then(|| ui.interact(r, id, Sense::DRAG).cursor(ui, Cursor::ResizeH));
                let hovered = o.as_ref().is_some_and(|o| o.hovered);
                let d = if right { -3.0 } else { 3.0 };
                let pulled = keys.input.drag.as_ref().and_then(|d| d.scale).is_some_and(|x| x.right == right);
                let ink = if pulled { t.accent } else if hovered { t.text_1 } else { t.text_2 };
                ui.draw.polyline(&[vec2(x + d, area.y + 3.0), vec2(x, area.y + 3.0), vec2(x, area.b() - 3.0), vec2(x + d, area.b() - 3.0)], 1.5, ink, false);
                ui.node(id, &name, r, Role::Key, tr("ui.stretch").text, |n| n.min_hit = 10.0);
                if hovered && !ui.pointer_busy() {
                    ui.set_hint(tr("ui.stretch").text);
                }
                if let Some(o) = o.filter(|o| o.drag_started && o.button == MouseButton::Left && keys.input.drag.is_none()) {
                    keys.input.drag = start(s, g, keys, &hit, o.origin);
                    if let Some(d) = &mut keys.input.drag {
                        d.scale = Some(Scale { right, first, last });
                    }
                    keys.input.own = true;
                }
            }
            ui.draw.pop_clip();
        }
    }
    fn keys_dragged(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, keys: &mut KeyRows) {
        let Some(mut d) = keys.input.drag.take() else { return };
        let cancel = ui.input.take(Mods::NONE, Key::Escape);
        if cancel || !ui.input.any_down() || ui.input.released.is_some() {
            if d.began {
                let phase = if cancel || d.err.is_some() { EditPhase::Cancel } else { EditPhase::End };
                let r = s.drag(phase, "", "keyframe", d.sent.clone().unwrap_or(Value::Null));
                if phase == EditPhase::Cancel || r.is_err() {
                    d.select(s, Time::ZERO);
                }
            }
            if cancel {
                ui.release();
                keys.input.press = None;
            }
            keys.input.frozen.clear();
            ui.relayout();
            return;
        }
        d.update(ui, s, g);
        keys.input.drag = Some(d);
    }
    /// A line of a tall row that is pulled.
    fn line_pulled(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, keys: &mut KeyRows) {
        let Some(mut p) = keys.input.pull.take() else { return };
        let cancel = ui.input.take(Mods::NONE, Key::Escape);
        if cancel || !ui.input.any_down() || ui.input.released.is_some() {
            p.end(s, cancel);
            keys.input.frozen.clear();
            keys.input.press = None;
            if cancel {
                ui.release();
            }
            ui.relayout();
            return;
        }
        p.update(ui, s, g);
        keys.input.own = true;
        keys.input.pull = Some(p);
    }
    fn keys_banded(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, _seq: &SequenceRef, keys: &mut KeyRows) {
        let Some(b) = keys.input.band.take() else { return };
        if ui.input.take(Mods::NONE, Key::Escape) {
            s.sub.set(b.base.clone());
            ui.release();
            return;
        }
        let x = g.ax.xf(b.frame);
        let y = if b.y < g.divider.cy() { b.y + s.tl.scroll_video - b.scroll.0 } else { b.y - (s.tl.scroll_audio - b.scroll.1) };
        let r = Rect::from_points(vec2(x, y), ui.input.mouse);
        let time = |x: f32| Time((g.ax.frame_at(x) * g.ax.fd) as i64);
        let (a, e) = (time(r.x), time(r.r()));
        let mut hits: Vec<(Obj, Id)> = vec![];
        for l in g.lanes.iter().filter(|l| l.drawer.h > 0.0 && l.drawer.y < r.b() && l.drawer.b() > r.y) {
            let Some(tr) = keys.rows(l.id) else { continue };
            for row in tr.between(r.y - l.drawer.y + l.shift, r.b() - l.drawer.y + l.shift) {
                let Row::Param { segs, .. } = &row.2 else { continue };
                if row.1 < 1.0 {
                    continue;
                }
                for sg in segs_in(segs, a, e) {
                    hits.extend(sg.anim().keys.iter().filter(|k| {
                        let (t, inside) = sg.at(k);
                        inside && t >= a && t <= e
                    }).map(|k| (sg.obj(k.t), sg.clip.id)));
                }
            }
        }
        let old: HashSet<Obj> = b.base.iter().filter(|o| o.kind() == Kind::Key).cloned().collect();
        let set: HashSet<Obj> = hits.iter().map(|h| h.0.clone()).collect();
        let mut v: Vec<Obj> = b.base.iter().filter(|o| o.kind() == Kind::Key && !(mods(ui).cmd() && set.contains(o))).cloned().collect();
        v.extend(hits.iter().map(|h| h.0.clone()).filter(|o| !old.contains(o)));
        s.sub.lead = v.last().cloned();
        s.sub.anchor = v.first().cloned();
        s.sub.set(v);
        choose(&mut keys.input, s, &hits);
        let t = ui.theme;
        let area = g.tracks();
        ui.overlay(|ui| {
            ui.draw.push_clip(area);
            ui.draw.rect(r, t.lift(0.06));
            let h = ui.draw.hair();
            ui.draw.dashed_rect(r, h, t.sel_edge.alpha(0.8), 4.0, 3.0, 0.0);
            ui.draw.pop_clip();
        });
        if ui.input.any_down() && ui.input.released.is_none() {
            keys.input.band = Some(b);
        }
        ui.relayout();
    }
    /// `keyframe.rows`: the selected tracks, else the selected clips, else the clip under the playhead.
    pub(super) fn rows_command(&mut self, ui: &mut Ui, s: &mut Session) {
        if !ui.command("keyframe.rows") {
            return;
        }
        let Some(q) = s.seq().cloned() else { return };
        let (tracks, with) = self.rows_targets(s, &q);
        if !tracks.is_empty() {
            self.keyrows.toggle_tracks(ui, &q, &tracks);
            return;
        }
        if with.is_empty() {
            let id = s.ids(Kind::Clip).first().copied().or_else(|| s.target_clip().map(|c| c.id));
            let name = id.map(|i| s.name(&Obj::Clip(i))).unwrap_or_default();
            let h = if name.is_empty() { tr("reason.no_clip").text.to_string() } else { trf("keyrows.none", &[("name", &name)]) };
            ui.answers(|ui| ui.set_hint(&h));
            return;
        }
        let with: Vec<Id> = with.into_iter().map(|c| c.0).collect();
        self.keyrows.toggle_clips(ui, &q, &with);
    }
}
fn keys_menu() -> pn_ui::prelude::Id {
    pn_ui::prelude::Id::new("timeline.keyrows.menu")
}
/// All keyframes of the row under a point, in the order of time.
fn in_row(keys: &KeyRows, l: &Lane, p: Vec2) -> Vec<(Obj, Id)> {
    let Some(tr) = keys.rows(l.id) else { return vec![] };
    match tr.at(p.y - l.drawer.y + l.shift).map(|r| &r.2) {
        Some(Row::Param { segs, .. }) => segs.iter().flat_map(|s| s.anim().keys.iter().filter(|k| s.at(k).1).map(|k| (s.obj(k.t), s.clip.id))).collect(),
        _ => vec![],
    }
}
fn all_keys(keys: &KeyRows, l: &Lane) -> Vec<(Obj, Id)> {
    let Some(tr) = keys.rows(l.id) else { return vec![] };
    tr.rows
        .iter()
        .flat_map(|r| match &r.2 {
            Row::Param { segs, .. } => segs.as_slice(),
            _ => &[],
        })
        .flat_map(|s| s.anim().keys.iter().filter(|k| s.at(k).1).map(|k| (s.obj(k.t), s.clip.id)))
        .collect()
}
/// The ranges of a tall row whose values go along stay as they are until the drag ends.
fn freeze(keys: &mut KeyRows) {
    let Some(d) = &keys.input.drag else { return };
    let Some((v, (track, row))) = d.value else { return };
    let addrs: HashSet<Arc<str>> = d.keys.iter().filter(|k| k.row == (track, row)).map(|k| k.addr.clone()).collect();
    let mut list: Vec<(Arc<str>, (f32, f32))> = vec![];
    if let Some(Row::Param { id, segs, .. }) = keys.rows(track).and_then(|r| r.rows.get(row)).map(|r| &r.2) {
        let def = keys.info(*id).def();
        list.extend(segs.iter().filter(|s| addrs.contains(&s.anim().addr)).map(|s| (s.anim().addr.clone(), range(keys, s, def, v.area))));
    }
    keys.input.frozen.extend(list);
}
/// A drag of every selected keyframe that has a row anywhere.
fn start(s: &Session, g: &Geom, rows: &KeyRows, h: &KeyHit, press: Vec2) -> Option<KeyDrag> {
    let base = s.seq()?.clone();
    let mut keys: Vec<DragKey> = vec![];
    let mut targets: Vec<(Time, String)> = vec![];
    let mut locked = HashSet::new();
    for t in base.tracks().filter(|t| t.locked) {
        locked.insert(t.id);
    }
    let (v0, v1) = g.ax.visible();
    for t in base.tracks() {
        let Some(tr) = rows.rows(t.id) else { continue };
        for (ri, (_, _, row)) in tr.rows.iter().enumerate() {
            let Row::Param { id, segs, .. } = row else { continue };
            let d = rows.info(*id).def();
            for sg in segs {
                let a = sg.anim();
                let seen = sg.clip.start < v1 && sg.clip.end() > v0;
                for k in a.keys.iter() {
                    let (at, inside) = sg.at(k);
                    if !s.sub.is_empty() && s.sub.contains(&sg.obj(k.t)) {
                        if !locked.contains(&t.id) {
                            keys.push(DragKey { row: (t.id, ri), def: d, v: k.v, addr: a.addr.clone(), target: a.target.clone(), param: d.id, t: k.t, zero: sg.zero(), room: inside.then(|| (sg.clip.start, sg.clip.end() - base.rate.frame_dur())) });
                        }
                    } else if seen && inside {
                        targets.push((at, String::new()));
                    }
                }
            }
        }
    }
    targets.sort_by_key(|t| t.0);
    targets.dedup_by_key(|t| t.0);
    let (Obj::Key(addr, t), _) = h.keys.first()? else { return None };
    let grabbed = keys.iter().position(|k| k.addr == *addr && k.t == *t)?;
    let name = crate::params::title_of(addr, Some(&base));
    let value = h.value.map(|v| (v, keys[grabbed].row));
    Some(KeyDrag { keys, grabbed, base, carry: Carry::new(&g.ax, press), targets, snap: None, name, began: false, copy: false, sent: None, err: None, plate: String::new(), value, dv: 0.0, stretch: false, scale: None })
}
/// The two keyframes at the ends of a stretch of a row.
fn start_stretch(s: &Session, g: &Geom, rows: &KeyRows, h: &LineHit, (a, b): (Time, Time), press: Vec2) -> Option<KeyDrag> {
    let first = h.seg.obj(a);
    let hit = KeyHit { locked: h.locked, keys: vec![(first, h.seg.clip.id)], at: h.seg.zero() + a, value: Some(values::value_drag(rows, h, press)) };
    let mut d = start(s, g, rows, &hit, press)?;
    let addr = h.seg.anim().addr.clone();
    d.keys.retain(|k| k.addr == addr && (k.t == a || k.t == b));
    d.grabbed = d.keys.iter().position(|k| k.t == a)?;
    d.stretch = true;
    Some(d)
}
fn ends(s: &Session, seq: &SequenceRef, rows: &KeyRows, of: (u64, usize, u64)) -> Option<Ends> {
    let mut out: Option<Ends> = None;
    for t in seq.tracks().filter(|t| !t.locked) {
        let Some(tr) = rows.rows(t.id) else { continue };
        for (_, _, row) in &tr.rows {
            let Row::Param { segs, .. } = row else { continue };
            for sg in segs {
                for k in sg.anim().keys.iter() {
                    let (at, inside) = sg.at(k);
                    if !inside || !s.sub.contains(&sg.obj(k.t)) {
                        continue;
                    }
                    let e = out.get_or_insert_with(|| Ends { of, first: at, last: at, hit: KeyHit { locked: false, keys: vec![(sg.obj(k.t), sg.clip.id)], at, value: None }, tracks: vec![] });
                    (e.first, e.last) = (e.first.min(at), e.last.max(at));
                    if e.tracks.last() != Some(&t.id) {
                        e.tracks.push(t.id)
                    }
                }
            }
        }
    }
    out
}
impl KeyDrag {
    /// The hand is back where it began: nothing is changed any more.
    fn as_before(&mut self, s: &mut Session) {
        if self.began {
            let doc = s.app.engine.doc.clone();
            let _ = doc.gesture(|_| Ok(()));
            let p = doc.snapshot();
            (s.f.seq, s.f.p) = (p.active().cloned(), p);
            (self.sent, self.err) = (None, None);
        }
    }
    /// The bracket in the hand: the end it stands at goes to a frame, the others between it and the other end in proportion.
    fn scaled(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom, c: Scale) {
        let m = mods(ui);
        self.carry.step(ui, &g.ax);
        let rate = g.ax.rate;
        let (anchor, end) = if c.right { (c.first, c.last) } else { (c.last, c.first) };
        let want = self.carry.frames;
        let base = self.base.clone();
        let f = Field { s, seq: &base, g, moving: &|_| false, home: &[end], playhead: true, keys: &self.targets };
        let offers = [Offer { t: end + Time((want * g.ax.fd) as i64) }];
        self.snap = if want == 0.0 {
            None
        } else if grammar::stepped(m) {
            f.land(&offers)
        } else if s.toggles.snap && !grammar::careful(m) {
            f.snap(&offers, self.snap.as_ref())
        } else {
            None
        };
        let to = self.snap.as_ref().map_or(rate.snap(end + Time((want * g.ax.fd) as i64)), |k| rate.snap(k.t));
        let mut k = (to - anchor).0 as f64 / (end - anchor).0 as f64;
        // each stays in what its clip shows
        let held = k;
        for x in &self.keys {
            let at = (x.zero + x.t - anchor).0 as f64;
            if let Some((a, b)) = x.room.filter(|_| at != 0.0) {
                let most = if at > 0.0 { (b - anchor).0 as f64 / at } else { (a - anchor).0 as f64 / at };
                k = k.min(most.max(1.0))
            }
        }
        k = k.max(0.01);
        if k != held {
            self.snap = None
        }
        let place = |x: &DragKey| rate.snap(anchor + (x.zero + x.t - anchor).mul_f64(k));
        if (k - 1.0).abs() < 1e-9 {
            self.as_before(s);
        } else {
            let edits: Vec<Value> = self.keys.iter().map(|x| json!({"target": x.target, "param": x.param, "at": (x.zero + x.t).secs()})).collect();
            let args = json!({"op": "scale", "edits": edits, "factor": k, "around": anchor.secs()});
            if self.sent.as_ref() != Some(&args) {
                let label = format!("{} · {} + {}", tr("keys.scale"), self.name, self.keys.len().saturating_sub(1));
                let phase = if self.began { EditPhase::Change } else { EditPhase::Begin };
                self.began = true;
                self.err = s.drag(phase, &label, "keyframe", args.clone()).err();
                self.sent = Some(args);
            }
        }
        if self.err.is_none() {
            let v: Vec<Obj> = self.keys.iter().map(|x| Obj::Key(x.addr.clone(), if k == 1.0 { x.t } else { place(x) - x.zero })).collect();
            s.sub.lead = v.get(self.grabbed).cloned();
            s.sub.set(v);
            s.remember_path();
        }
        self.plate = format!("{:.0} %  {}  {}", k * 100.0, timecode(&self.base, rate.snap(anchor + (end - anchor).mul_f64(k))), trf("keyrows.n", &[("n", &self.keys.len().to_string())]));
        match &self.err {
            Some(e) => ui.drag_plate(e, true),
            None => ui.drag_plate(&self.plate, held != k),
        }
        ui.cursor(Cursor::ResizeH);
    }
    fn select(&self, s: &mut Session, d: Time) {
        let v: Vec<Obj> = self.keys.iter().map(|k| Obj::Key(k.addr.clone(), k.t + d)).collect();
        s.sub.lead = v.get(self.grabbed).cloned();
        s.sub.set(v);
        s.remember_path();
    }
    fn update(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        if let Some(c) = self.scale {
            return self.scaled(ui, s, g, c);
        }
        let m = mods(ui);
        self.carry.step(ui, &g.ax);
        let rate = g.ax.rate;
        // a tall row: the first movement decides between time and value; ⇧ has its own rule (G-21)
        let careful = grammar::careful(m);
        let hand = vec2((self.carry.frames * g.ax.ppf) as f32, self.carry.dy);
        let d2 = match &mut self.value {
            Some(_) if self.stretch => vec2(0.0, hand.y),
            Some((v, _)) if !careful => v.keep.step(hand),
            _ => vec2(hand.x, if careful && self.carry.lock == Some(false) { hand.y } else if careful { 0.0 } else { hand.y }),
        };
        if careful {
            if let Some((v, _)) = &mut self.value {
                v.keep = grammar::Keep::default();
            }
        }
        let want = if self.stretch {
            0.0
        } else if self.value.is_some() && !careful { d2.x as f64 / g.ax.ppf } else if self.carry.lock == Some(false) { 0.0 } else { self.carry.frames };
        let up = if self.stretch { self.carry.dy } else if self.value.is_none() { 0.0 } else if !careful { d2.y } else if self.carry.lock == Some(false) { self.carry.dy } else { 0.0 };
        self.dv = self.value.as_ref().map_or(0.0, |(v, _)| ValueDrag::of(up, v.per_pt));
        let k = &self.keys[self.grabbed];
        let at = k.zero + k.t;
        let base = self.base.clone();
        let f = Field { s, seq: &base, g, moving: &|_| false, home: &[at], playhead: true, keys: &self.targets };
        let offers = [Offer { t: at + Time((want * g.ax.fd) as i64) }];
        self.snap = if want == 0.0 {
            None
        } else if grammar::stepped(m) {
            f.land(&offers)
        } else if s.toggles.snap && !grammar::careful(m) {
            f.snap(&offers, self.snap.as_ref())
        } else {
            None
        };
        let df = match &self.snap {
            Some(k) => rate.to_frame_round(k.t) - rate.to_frame_round(at),
            None => want.round() as i64,
        };
        let mut d = rate.from_frame(rate.to_frame_round(at) + df) - rate.from_frame(rate.to_frame_round(at));
        if let Some(sn) = &self.snap {
            // exactly on the target
            d = sn.t - at;
        }
        // a drag keeps every keyframe in the visible part of its clip
        let (mut lo, mut hi) = (Time(i64::MIN / 4), Time(i64::MAX / 4));
        for k in &self.keys {
            if let Some((a, b)) = k.room {
                let at = k.zero + k.t;
                (lo, hi) = (lo.max(a - at), hi.min(b.max(a) - at));
            }
        }
        let held = d;
        if hi >= lo {
            d = d.clamp(lo.min(Time::ZERO), hi.max(Time::ZERO));
        }
        if held != d {
            self.snap = None;
        }
        self.copy = grammar::makes_copy(m);
        if d == Time::ZERO && self.dv == 0.0 && !self.copy {
            self.as_before(s);
        } else {
            let edits: Vec<Value> = self
                .keys
                .iter()
                .map(|k| {
                    let at = k.zero + k.t;
                    let mut e = json!({"target": k.target, "param": k.param, "at": at.secs(), "to": (at + d).secs()});
                    if self.copy {
                        e["copy"] = json!(true);
                    }
                    // values of the row that is pulled, all of its selected keyframes by the same
                    if let Some((v, row)) = self.value.filter(|(_, row)| *row == k.row && self.dv != 0.0) {
                        e["v"] = pn_model::spoken::show_json(pn_model::spoken::of_def(k.def), &value_of(k.def, k.v, v.comp, self.dv, v.limits));
                        let _ = row;
                    }
                    e
                })
                .collect();
            let args = json!({"op": "edit", "edits": edits});
            if self.sent.as_ref() != Some(&args) {
                let what = tr(if self.copy { "keys.copy" } else { "keys.move" });
                let more = if self.keys.len() > 1 { format!(" + {}", self.keys.len() - 1) } else { String::new() };
                let label = format!("{what} · {}{more}", self.name);
                let phase = if self.began { EditPhase::Change } else { EditPhase::Begin };
                self.began = true;
                self.err = s.drag(phase, &label, "keyframe", args.clone()).err();
                self.sent = Some(args);
            }
        }
        if self.err.is_none() {
            self.select(s, d);
        }
        if let Some((v, _)) = self.value {
            if !careful && !self.stretch {
                v.show(ui);
            }
        }
        let n = if self.keys.len() > 1 { format!("  {}", trf("keyrows.n", &[("n", &self.keys.len().to_string())])) } else { String::new() };
        let val = match (&self.value, self.keys.get(self.grabbed)) {
            (Some((v, row)), Some(k)) if *row == k.row => num!("  {:.3}", (k.v[if v.comp == ALL { 0 } else { v.comp }] + self.dv).clamp(v.limits.0, v.limits.1)).replace('-', "\u{2212}"),
            _ => String::new(),
        };
        self.plate = format!("{}{}  {}{val}{n}", if self.copy { "+ " } else { "" }, delta_text(rate, rate.to_frame_round(at + d) - rate.to_frame_round(at)), timecode(&self.base, at + d));
        match &self.err {
            Some(e) => ui.drag_plate(e, true),
            None => ui.drag_plate(&self.plate, held != d),
        }
        ui.cursor(Cursor::Grabbing);
    }
}
