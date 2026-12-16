//! Keyframe lanes and graphs (C-35). Keyframes are objects of the application's selection; time is in frames, `View::zx` points per frame.
use super::param::NumCfg;
use super::time::{Seek, TimeBase, axis_drag, ruler_steps};
use super::*;
use crate::color::Color;
use crate::core::{Axes, EditPhase, ItemEvent, Items, ItemsOpts, MouseButton, NavOpts, RectExt, Selection, Sense, View, grammar, minus};
use crate::i18n::tr;
use crate::render::Align;
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};
use std::hash::Hash;

/// Interpolation of the segment after a key.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum KeyInterp {
    #[default]
    Linear,
    Hold,
    Bezier,
    /// Handles of its own in value units (`KeyMark::h`).
    Free,
    /// A place moves along a curve; its handles are in the picture.
    Path,
}
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct KeyMark {
    /// Frame.
    pub t: f64,
    pub v: f32,
    pub interp: KeyInterp,
    /// Bézier handles of the segment after the key, normalized to it (x1, y1, x2, y2).
    pub ease: [f32; 4],
    /// `Free`: what its handles add to the value of this key and of the next.
    pub h: [f32; 2],
    /// Skipped (`D`).
    pub off: bool,
}
impl KeyMark {
    pub fn new(t: f64, v: f32, interp: KeyInterp) -> Self {
        KeyMark { t, v, interp, ease: [0.42, 0.0, 0.58, 1.0], h: [0.0; 2], off: false }
    }
}
/// One lane. A group row shows the union of the lanes that follow it with a larger depth.
#[derive(Clone)]
pub struct KeyRow<'a> {
    /// Automation segment.
    pub seg: &'a str,
    pub name: &'a str,
    pub depth: u8,
    pub group: bool,
    pub keys: &'a [KeyMark],
    /// The value at a frame, where what the marks say is not all of it.
    pub value: Option<&'a dyn Fn(f64) -> f32>,
    /// Number in the left column.
    pub param: Option<(&'a ParamDesc<'a>, ParamVal<'a>)>,
    /// Height of the graph; None = lane only.
    pub graph: Option<f32>,
    /// Value range of the graph.
    pub range: (f32, f32),
    pub color: Color,
    /// Why its curve cannot be pulled; said where the hand is.
    pub locked: Option<&'a str>,
}
impl<'a> KeyRow<'a> {
    /// The value at a frame.
    pub fn at(&self, f: f64) -> f32 {
        self.value.map_or_else(|| lane_value(self.keys, f), |v| v(f))
    }
    pub fn group(seg: &'a str, name: &'a str, depth: u8) -> Self {
        KeyRow { seg, name, depth, group: true, keys: &[], value: None, param: None, graph: None, range: (0.0, 1.0), color: Color::CLEAR, locked: None }
    }
    pub fn lane(seg: &'a str, name: &'a str, depth: u8, keys: &'a [KeyMark]) -> Self {
        let (lo, hi) = keys.iter().fold((f32::MAX, f32::MIN), |a, k| (a.0.min(k.v), a.1.max(k.v)));
        let pad = ((hi - lo) * 0.15).max(0.01);
        let range = if keys.is_empty() { (0.0, 1.0) } else { (lo - pad, hi + pad) };
        KeyRow { keys, range, ..KeyRow::group(seg, name, depth) }.not_group()
    }
    fn not_group(mut self) -> Self {
        self.group = false;
        self
    }
    pub fn param(mut self, d: &'a ParamDesc<'a>, v: ParamVal<'a>) -> Self {
        self.param = Some((d, v));
        self
    }
    pub fn graph(mut self, h: Option<f32>) -> Self {
        self.graph = h;
        self
    }
    pub fn locked(mut self, why: Option<&'a str>) -> Self {
        self.locked = why;
        self
    }
    fn height(&self) -> f32 {
        dim::ROW + self.graph.map_or(0.0, |h| h.clamp(64.0, 320.0))
    }
}
/// What the user did.
#[derive(Clone, Debug, PartialEq)]
pub enum KeyAct {
    /// New times and values of dragged keys: (row, index before the drag, frame, value). With `copy` the originals stay (⌥).
    Move { keys: Vec<(usize, usize, f64, f32)>, phase: EditPhase, copy: bool },
    /// Bézier handles of the segment after a key.
    Ease { row: usize, index: usize, ease: [f32; 4], phase: EditPhase },
    /// Handles in value units of the segment after a key: shares of its time, what they add to the values at its ends.
    Handles { row: usize, index: usize, x: [f32; 2], h: [f32; 2], phase: EditPhase },
    /// A new keyframe, pulled out of the line at a frame: its frame and value as the drag has them.
    Pull { row: usize, frame: f64, value: f32, phase: EditPhase },
    /// A new keyframe there (⌥-click): `value` is the line's, or the one under the pointer on empty ground.
    Add { row: usize, frame: f64, value: f32 },
    /// A click on the line is no edit: it makes the parameter the subject.
    Choose(usize),
    /// Show or hide the graph of a lane, or its new height.
    Graph(usize, Option<f32>),
    /// Edit of the number in the left column.
    Param(usize, ParamAct),
}
pub struct KeysOut<K> {
    pub events: Vec<ItemEvent<K>>,
    pub acts: Vec<KeyAct>,
    pub seek: Option<Seek>,
    /// Value ranges of the rows as they were drawn: they stand still while something is dragged.
    pub ranges: Vec<(f32, f32)>,
}
/// y(x) of the cubic Bézier (0,0) (x1,y1) (x2,y2) (1,1).
pub fn ease_value(e: [f32; 4], x: f32) -> f32 {
    let b = |a: f32, c: f32, t: f32| 3.0 * (1.0 - t) * (1.0 - t) * t * a + 3.0 * (1.0 - t) * t * t * c + t * t * t;
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let m = (lo + hi) * 0.5;
        if b(e[0], e[2], m) < x { lo = m } else { hi = m }
    }
    b(e[1], e[3], (lo + hi) * 0.5)
}
/// Value of a segment with handles of its own at the share `u` of its time.
fn free_value(a: &KeyMark, b: &KeyMark, u: f32) -> f32 {
    let c = |p: [f32; 4], t: f32| {
        let r = 1.0 - t;
        p[0] * r * r * r + 3.0 * p[1] * r * r * t + 3.0 * p[2] * r * t * t + p[3] * t * t * t
    };
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for _ in 0..24 {
        let m = (lo + hi) * 0.5;
        if c([0.0, a.ease[0], a.ease[2], 1.0], m) < u { lo = m } else { hi = m }
    }
    c([a.v, a.v + a.h[0], b.v + a.h[1], b.v], (lo + hi) * 0.5)
}
/// Value of a lane at a frame.
pub fn lane_value(keys: &[KeyMark], t: f64) -> f32 {
    let k: Vec<&KeyMark> = keys.iter().filter(|k| !k.off).collect();
    let (Some(first), Some(last)) = (k.first(), k.last()) else { return 0.0 };
    if t <= first.t {
        return first.v;
    }
    if t >= last.t {
        return last.v;
    }
    let i = k.partition_point(|q| q.t <= t) - 1;
    let (a, b) = (k[i], k[i + 1]);
    let u = ((t - a.t) / (b.t - a.t).max(1e-9)) as f32;
    match a.interp {
        KeyInterp::Hold => a.v,
        KeyInterp::Linear => a.v + (b.v - a.v) * u,
        KeyInterp::Bezier => a.v + (b.v - a.v) * ease_value(a.ease, u),
        KeyInterp::Free => free_value(a, b, u),
        KeyInterp::Path => a.v + (b.v - a.v) * u,
    }
}
/// A keyframe as it looks everywhere: diamond linear, square hold, disc Bézier; hollow when it is skipped.
pub fn key_mark(ui: &mut Ui, c: Vec2, interp: KeyInterp, fill: Color, border: Option<(f32, Color)>, off: bool) {
    KeyLanes::diamond(ui, c, interp, fill, border, off);
}
pub struct KeyLanes<'a> {
    key: &'a str,
    base: TimeBase,
    rows: &'a [KeyRow<'a>],
    head: f64,
    range: (f64, f64),
    targets: &'a [i64],
    snap: bool,
}
#[derive(Clone)]
struct DragKey<K> {
    row: usize,
    index: usize,
    key: K,
    mark: KeyMark,
}
#[derive(Clone)]
struct State<K> {
    base: Vec<DragKey<K>>,
    last: Vec<(usize, usize, f64, f32)>,
    /// (grabbed end is the right one, travelled frames)
    stretch: Option<(bool, f64)>,
    began: bool,
    in_graph: bool,
    copy: bool,
    keep: grammar::Keep,
}
impl<K> Default for State<K> {
    fn default() -> Self {
        State { base: vec![], last: vec![], stretch: None, began: false, in_graph: false, copy: false, keep: grammar::Keep::default() }
    }
}
/// A line that is being pulled.
#[derive(Clone, Copy, Default)]
struct Pull {
    live: bool,
    began: bool,
    from: Vec2,
    frame: f64,
    value: f32,
    span: f32,
    keep: grammar::Keep,
    last: (f64, f32),
}
/// The kept axis of a drag, for the thin line that shows it: row, level or upright, frame and value of the place it goes through.
type Shown = Option<(usize, bool, f64, f32)>;
/// Height of a graph that is opened.
const GRAPH: f32 = 96.0;
const LEFT: f32 = 136.0;
const RULER: f32 = 18.0;
/// Radius of the head of the playhead.
const HEAD: f32 = 4.0;

impl<'a> KeyLanes<'a> {
    /// `range` = first and last frame of the object.
    pub fn new(key: &'a str, base: TimeBase, rows: &'a [KeyRow<'a>], range: (f64, f64)) -> Self {
        KeyLanes { key, base, rows, head: 0.0, range, targets: &[], snap: true }
    }
    pub fn head(mut self, f: f64) -> Self {
        self.head = f;
        self
    }
    /// Frames ⌘-drags land on and drags snap to.
    pub fn targets(mut self, t: &'a [i64]) -> Self {
        self.targets = t;
        self
    }
    pub fn snap(mut self, on: bool) -> Self {
        self.snap = on;
        self
    }
    /// `key_of(row, index)` names a keyframe in the selection.
    pub fn show<K: Clone + Eq + Hash + 'static>(
        self,
        ui: &mut Ui,
        r: Rect,
        view: &mut View,
        sel: &mut Selection<K>,
        key_of: &dyn Fn(usize, usize) -> K,
    ) -> KeysOut<K> {
        // the scale of a graph stands still from the press to the release, whatever the keyframes do in it (G-19)
        let held = ui.id_of(self.key).child("ranges");
        if ui.input.pressed.is_some() && r.contains(ui.input.mouse) {
            *ui.state::<Vec<(String, (f32, f32))>>(held) = self.rows.iter().map(|r| (r.seg.to_string(), r.range)).collect();
        } else if !ui.input.any_down() && ui.input.released.is_none() {
            ui.remove_state::<Vec<(String, (f32, f32))>>(held);
        }
        let kept = ui.state_ref::<Vec<(String, (f32, f32))>>(held).cloned().unwrap_or_default();
        let rows: Vec<KeyRow> = self
            .rows
            .iter()
            .map(|r| KeyRow { range: kept.iter().find(|k| k.0 == r.seg).map_or(r.range, |k| k.1), ..r.clone() })
            .collect();
        KeyLanes { key: self.key, base: self.base, rows: &rows, head: self.head, range: self.range, targets: self.targets, snap: self.snap }.draw(ui, r, view, sel, key_of)
    }
    fn draw<K: Clone + Eq + Hash + 'static>(
        self,
        ui: &mut Ui,
        r: Rect,
        view: &mut View,
        sel: &mut Selection<K>,
        key_of: &dyn Fn(usize, usize) -> K,
    ) -> KeysOut<K> {
        let t = ui.theme;
        let id = ui.make_id(self.key);
        ui.push_scope_id(id, self.key);
        let mut out = KeysOut { events: vec![], acts: vec![], seek: None, ranges: self.rows.iter().map(|r| r.range).collect() };
        let mut st = ui.remove_state::<State<K>>(id).unwrap_or_default();
        ui.draw.rect(r, t.bg_panel);
        let mut body = r;
        let head = body.cut_t(RULER);
        let time = rect(r.x + LEFT, r.y, r.w - LEFT, r.h);
        let content = rect(self.range.0 as f32, 0.0, (self.range.1 - self.range.0) as f32, time.h);
        let o = NavOpts {
            axes: Axes::X,
            min: (0.001, 1.0),
            max: (200.0, 1.0),
            content: Some(content),
            fit: Some(content),
            pad: 24.0,
            ..Default::default()
        };
        ui.canvas("view", rect(time.x, body.y, time.w, body.h), view, &o);
        view.y = 0.0;
        let v = *view;
        out.seek = self.ruler(ui, rect(time.x, head.y, time.w, head.h), &v);
        ui.draw.hline(r.x, head.b() - ui.draw.hair(), r.w, t.bg_app);
        let total: f32 = self.rows.iter().map(KeyRow::height).sum();
        // (keyframes are objects: a double-click opens one, its value for typing, GT-2)
        let opts = ItemsOpts { movable: true, verbs: true, ..Default::default() };
        // Order of all keys, for ranges and siblings.
        let flat: Vec<(usize, usize)> =
            self.rows.iter().enumerate().flat_map(|(r, row)| (0..row.keys.len()).map(move |i| (r, i))).collect();
        let name = |r: usize, i: usize| -> K {
            st.base.iter().find(|b| b.row == r && b.index == i).map_or_else(|| key_of(r, i), |b| b.key.clone())
        };
        let names: Vec<((usize, usize), K)> = flat.iter().map(|(r, i)| ((*r, *i), name(*r, *i))).collect();
        let find = |k: &K| names.iter().find(|x| x.1 == *k).map(|x| x.0);
        let range = |a: &K, b: &K| -> Vec<K> {
            let f = |k: &K| names.iter().position(|x| x.1 == *k).unwrap_or(0);
            let (a, b) = (f(a), f(b));
            names[a.min(b)..=a.max(b)].iter().map(|x| x.1.clone()).collect()
        };
        let lane_area = rect(time.x, body.y, time.w, body.h);
        let mut moved = None;
        let mut events = vec![];
        let mut acts = std::mem::take(&mut out.acts);
        ScrollArea::vertical("rows").show(ui, body, |ui| {
            let full = ui.alloc_fill(total.max(1.0));
            let mut it = Items::begin(ui, "keys", rect(time.x, full.y, time.w, total.max(body.h)), sel, &range, opts);
            let shown: Shown = *ui.state(id.child("keep"));
            let mut y = full.y;
            for (ri, row) in self.rows.iter().enumerate() {
                let h = row.height();
                let rr = rect(r.x, y, r.w, h);
                y += h;
                if !ui.draw.visible(rr) {
                    continue;
                }
                self.left(ui, rr, ri, row, &mut acts);
                let lane = rect(time.x, rr.y, time.w, dim::ROW);
                ui.draw.push_scroll_clip(lane_area);
                ui.draw.rect(lane, t.bg_lane);
                ui.draw.hline(r.x, rr.b() - ui.draw.hair(), r.w, t.line_soft);
                if row.group {
                    self.group_row(ui, &mut it, lane, ri, &v, &name);
                } else {
                    self.lane(ui, &mut it, lane, ri, row, &v, &name, id.child("ingraph"), &mut acts);
                    if row.graph.is_some() {
                        self.graph(
                            ui,
                            &mut it,
                            rect(time.x, rr.y + dim::ROW, time.w, h - dim::ROW),
                            ri,
                            row,
                            &v,
                            &name,
                            id.child("ingraph"),
                            &mut acts,
                            shown,
                        );
                    }
                }
                ui.draw.pop_clip();
            }
            let all = || names.iter().map(|x| x.1.clone()).collect::<Vec<K>>();
            let nav = |lead: Option<&K>, _: i32, dy: i32| -> Option<K> {
                let (r, i) = find(lead?)?;
                let n = self.rows[r].keys.len() as i32;
                let j = match dy {
                    i32::MIN => 0,
                    i32::MAX => n - 1,
                    d => (i as i32 + d).clamp(0, n - 1),
                };
                Some(name(r, j as usize))
            };
            let g = it.moved().map(|m| m.grabbed.clone());
            let (e, m) = it.end(ui, &all, &nav);
            events = e;
            moved = m.map(|m| (m, g));
        });
        // Dragging keys.
        if let Some((m, _)) = &moved {
            if m.phase == EditPhase::Begin {
                st.base = names
                    .iter()
                    .filter(|x| sel.contains(&x.1))
                    .map(|((r, i), k)| DragKey { row: *r, index: *i, key: k.clone(), mark: self.rows[*r].keys[*i] })
                    .collect();
                st.last.clear();
                st.in_graph = *ui.state::<bool>(id.child("ingraph"));
                st.keep = grammar::Keep::default();
            }
            // in a graph a key changes time and value: the first movement decides which (⇧ has its own rule, G-21)
            let total = if st.in_graph && !m.careful { st.keep.step(m.total) } else { m.total };
            let dt = (total.x as f64) / v.zx;
            let grabbed = st.base.iter().find(|b| b.key == m.grabbed).or(st.base.first()).cloned();
            if let Some(g) = grabbed {
                let mut d = self.land(g.mark.t + dt, m.stepped, m.careful, v.zx) - g.mark.t;
                let lo = st.base.iter().map(|b| b.mark.t).fold(f64::MAX, f64::min);
                d = d.max(self.range.0 - lo);
                let keys: Vec<(usize, usize, f64, f32)> = st
                    .base
                    .iter()
                    .map(|b| {
                        let row = &self.rows[b.row];
                        let dv = match row.graph {
                            Some(h) if st.in_graph => -total.y / (h.clamp(64.0, 320.0) - 16.0) * (row.range.1 - row.range.0),
                            _ => 0.0,
                        };
                        (b.row, b.index, b.mark.t + d, b.mark.v + dv)
                    })
                    .collect();
                let (tc, vs) = (
                    self.base.timecode((g.mark.t + d).round() as i64),
                    keys.iter().find(|k| k.0 == g.row && k.1 == g.index).map_or(0.0, |k| k.3),
                );
                let kept = st.keep.axis.filter(|_| st.in_graph && !m.careful && !m.phase.finishes());
                *ui.state::<Shown>(id.child("keep")) = kept.map(|a| (g.row, a, g.mark.t, g.mark.v));
                match m.phase {
                    EditPhase::Cancel => {
                        let back = st.base.iter().map(|b| (b.row, b.index, b.mark.t, b.mark.v)).collect();
                        acts.push(KeyAct::Move { keys: back, phase: EditPhase::Cancel, copy: false });
                        st.base.clear();
                    }
                    EditPhase::End => {
                        acts.push(KeyAct::Move { keys: st.last.clone(), phase: EditPhase::End, copy: st.copy });
                        st.base.clear();
                    }
                    phase => {
                        st.copy = m.copy;
                        if keys != st.last {
                            st.last = keys.clone();
                            acts.push(KeyAct::Move { keys, phase, copy: m.copy });
                        }
                        let s = if st.in_graph { crate::num!("{tc}  {vs:.3}") } else { tc };
                        ui.drag_plate(&s.replace('-', "−"), false);
                    }
                }
            }
        }
        self.brackets(ui, rect(time.x, head.y, time.w, head.h), lane_area, &v, &names, sel, &mut st, &mut acts);
        // Playhead.
        let hx = ui.draw.snap(v.sx(time, self.head));
        ui.draw.push_clip(rect(time.x, r.y, time.w, r.h));
        let hy = head.b() - HEAD - 0.5;
        ui.draw.rect(rect(hx, hy, 1.0, r.b() - hy), t.accent);
        ui.draw.circle(vec2(hx + 0.5, hy), HEAD, t.accent);
        ui.draw.slit(vec2(hx + 0.5, hy), 2.5, 6.0, t.bg_app, None);
        ui.draw.pop_clip();
        ui.draw.rect(rect(time.x - ui.draw.hair(), r.y, ui.draw.hair(), r.h), t.bg_app);
        out.acts = acts;
        out.events = events;
        *ui.state::<State<K>>(id) = st;
        ui.pop_scope();
        let n = flat.len();
        ui.node(id, self.key, r, Role::Canvas, tr("ui.keyframes").text, |x| {
            x.value(format!("{n} keyframes"));
        });
        out
    }
    fn land(&self, f: f64, stepped: bool, careful: bool, zx: f64) -> f64 {
        if stepped {
            let fps = self.base.rate.nominal() as f64;
            return self
                .targets
                .iter()
                .map(|t| *t as f64)
                .min_by(|a, b| (a - f).abs().total_cmp(&(b - f).abs()))
                .unwrap_or((f / fps).round() * fps);
        }
        if self.snap && !careful {
            let near =
                self.targets.iter().map(|t| *t as f64).chain([self.head.round()]).min_by(|a, b| (a - f).abs().total_cmp(&(b - f).abs()));
            if let Some(n) = near.filter(|n| (n - f).abs() * zx <= grammar::SNAP_IN as f64) {
                return n;
            }
        }
        f.round()
    }
    fn ruler(&self, ui: &mut Ui, r: Rect, v: &View) -> Option<Seek> {
        let t = ui.theme;
        ui.draw.push_scroll_clip(r);
        ui.draw.rect(r, t.bg_lane);
        let s = ruler_steps(self.base.rate, v.zx);
        let hair = ui.draw.hair();
        let mut f = (v.x.floor() as i64).div_euclid(s.major) * s.major;
        let last = (v.x + r.w as f64 / v.zx).ceil() as i64;
        while f <= last {
            let mut k = 0;
            while k < s.major {
                let x = ui.draw.snap(v.sx(r, (f + k) as f64));
                let h = if k == 0 { 9.0 } else { 4.0 };
                ui.draw.rect(rect(x, r.b() - h, hair, h), if k == 0 { t.line_strong } else { t.line_firm });
                k += s.minor;
            }
            let x = ui.draw.snap(v.sx(r, f as f64));
            // the first label only whole; labels above, the head of the playhead below them, as in the timeline
            if x + 4.0 >= r.x {
                ui.draw.text(x + 4.0, ui.draw.snap(r.y + 9.0), &self.base.timecode(f), N10, t.text_3);
            }
            f += s.major;
        }
        let id = ui.id_of("ruler");
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        let len = self.range.1.ceil() as i64;
        let seek = axis_drag(ui, &o, r, v, self.targets, self.base, Some(len));
        ui.draw.pop_clip();
        ui.node(id, "ruler", r, Role::Ruler, tr("ui.ruler").text, |n| {
            n.min_hit = 16.0;
        });
        seek
    }
    fn left(&self, ui: &mut Ui, rr: Rect, ri: usize, row: &KeyRow, acts: &mut Vec<KeyAct>) {
        let t = ui.theme;
        let mut l = rect(rr.x, rr.y, LEFT, dim::ROW);
        l.cut_l(6.0 + 6.0 * row.depth as f32);
        if !row.group {
            let b = l.cut_r(20.0);
            let key = format!("graph.{}", row.seg);
            let open = row.graph.is_some();
            if IconButton::new("ease_both", Caption::keyed(&key, tr("ui.graph").text))
                .small()
                .on(open)
                .at(b.centered(18.0, 18.0))
                .show(ui)
                .clicked
            {
                acts.push(KeyAct::Graph(ri, if open { None } else { Some(GRAPH) }));
            }
        }
        match &row.param {
            Some((d, v)) => {
                // Dot, name, number: the unit is in the tooltip.
                let r = l.mid_strip(22.0);
                let got = ui.scope(row.seg, |ui| {
                    ui.param_frame(r, d, v, |ui, c| {
                        if c.subject {
                            let fill = ui.theme.bg_sel;
                            ui.draw.rrect(r, R3, fill);
                        }
                        let mut b = r;
                        ui.modified_dot(b.cut_l(10.0), d, v, &mut c.acts);
                        let nr = b.cut_r(42.0).mid_strip(20.0);
                        ui.param_label(b.pad(0.0, 0.0, 2.0, 0.0), d, v, c);
                        let id = ui.id_of("value");
                        let cfg = NumCfg { bare: true, pad: 3.0, lit: c.subject, key: KeyState::None, ..NumCfg::of(d, v) };
                        let n = ui.number(id, nr, v.v[0], &cfg);
                        c.take_number(ui, &n, id, 0);
                        ui.number_node(id, d, v, &n, 0);
                        ui.emit_number(&mut c.acts, d, v, &n, id, 0);
                    })
                });
                acts.extend(got.into_iter().map(|a| KeyAct::Param(ri, a)));
            }
            None => {
                ui.draw.text_elided(
                    l,
                    row.name,
                    if row.group { T11.weight(600) } else { T11 },
                    t.text_2,
                    Align::Left,
                    crate::text::Elide::End,
                );
            }
        }
        if let Some(h) = row.graph {
            // Value axis labels and the height grip.
            let g = rect(rr.x, rr.y + dim::ROW, LEFT, rr.h - dim::ROW);
            let (lo, hi) = row.range;
            let fmt = row.param.as_ref().map(|p| p.0.fmt());
            for i in 0..=3 {
                let k = i as f32 / 3.0;
                let val = lo + (hi - lo) * k;
                let s = fmt.map_or_else(|| crate::num!("{val:.2}"), |f| f.number(val)).replace('-', "−");
                let y = g.b() - 8.0 - k * (g.h - 16.0);
                ui.draw.text_in(rect(g.x, y - 7.0, g.w - 6.0, 14.0), &s, N10, t.text_3, Align::Right);
            }
            let hid = ui.id_of(("height", ri));
            let grip = rect(rr.x, rr.b() - 3.0, LEFT, 6.0);
            let o = ui.interact(grip, hid, Sense::CLICK | Sense::DRAG).cursor(ui, crate::core::Cursor::ResizeV);
            let pulled = ui.edge(hid, grip);
            if o.double_clicked && h != GRAPH {
                acts.push(KeyAct::Graph(ri, Some(GRAPH)));
            }
            if o.pressed || o.drag_started {
                *ui.state::<f32>(hid) = h;
            }
            if ui.taken_back(&o) {
                acts.push(KeyAct::Graph(ri, Some(*ui.state::<f32>(hid))));
            } else if o.dragging && o.delta.y != 0.0 || pulled != 0.0 {
                acts.push(KeyAct::Graph(ri, Some((h + if pulled != 0.0 { pulled } else { o.delta.y }).clamp(64.0, 320.0))));
            }
            let seg = format!("height.{}", row.seg);
            ui.node(hid, seg.as_str(), grip, Role::Splitter, tr("ui.graph_height").text, |n| {
                n.min_hit = 6.0;
            });
        }
    }
    fn diamond(ui: &mut Ui, c: Vec2, interp: KeyInterp, fill: Color, border: Option<(f32, Color)>, off: bool) {
        let t = ui.theme;
        let (fill, border) = if off { (t.bg_lane, Some((1.0, fill))) } else { (fill, border) };
        match interp {
            KeyInterp::Linear => {
                let h = 4.5 * std::f32::consts::SQRT_2 * 0.82;
                ui.draw.poly(&[vec2(c.x, c.y - h), vec2(c.x + h, c.y), vec2(c.x, c.y + h), vec2(c.x - h, c.y)], fill, border);
            }
            KeyInterp::Hold => {
                let r = rect(c.x - 4.0, c.y - 4.0, 8.0, 8.0);
                let mut b = crate::render::BoxStyle::new(fill);
                if let Some((w, c)) = border {
                    b = b.border(w, c);
                }
                ui.draw.boxed_free(r, &b);
            }
            KeyInterp::Bezier | KeyInterp::Free | KeyInterp::Path => match border {
                Some((w, b)) => ui.draw.circle_bordered(c, 4.5, fill, w, b),
                None => ui.draw.circle(c, 4.5, fill),
            },
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn lane<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &mut Ui,
        it: &mut Items<K>,
        lane: Rect,
        ri: usize,
        row: &KeyRow,
        v: &View,
        name: &dyn Fn(usize, usize) -> K,
        graph_press: Id,
        acts: &mut Vec<KeyAct>,
    ) {
        let t = ui.theme;
        let cy = lane.cy();
        let hair = ui.draw.hair();
        let x = |f: f64| v.sx(lane, f);
        // ⌥-click on the lane sets a keyframe with the value that is there (G-20)
        if grammar::makes_copy(ui.input.mods) {
            let o = ui.interact(lane, ui.id_of(("add", ri)), Sense::CLICK);
            if o.hovered {
                ui.cursor(crate::core::Cursor::Crosshair);
            }
            if o.clicked && row.keys.iter().all(|k| (x(k.t) - ui.input.mouse.x).abs() > 8.0) {
                self.add(ui, ri, row, v.to_world(lane, ui.input.mouse).0, acts);
            }
        }
        for w in row.keys.windows(2) {
            let (a, b) = (x(w[0].t), x(w[1].t));
            if b < lane.x || a > lane.r() {
                continue;
            }
            let idx = row.keys.iter().position(|k| k.t == w[0].t).unwrap_or(0);
            let lit = it.selection().contains(&name(ri, idx)) && it.selection().contains(&name(ri, idx + 1));
            let c = if lit { t.accent } else { t.line_strong };
            match w[0].interp {
                KeyInterp::Linear => ui.draw.rect(rect(a, cy - 0.5, b - a, 1.0), c),
                KeyInterp::Hold => {
                    ui.draw.rect(rect(a, cy + 2.5, b - a, 1.0), c);
                    ui.draw.rect(rect(b - hair, cy - 2.5, hair.max(1.0), 6.0), c);
                }
                KeyInterp::Bezier | KeyInterp::Free | KeyInterp::Path => ui.draw.bezier(
                    [vec2(a, cy + 3.0), vec2(a + (b - a) * 0.4, cy + 3.0), vec2(b - (b - a) * 0.4, cy - 3.0), vec2(b, cy - 3.0)],
                    1.0,
                    c,
                    c,
                ),
            }
        }
        for (i, k) in row.keys.iter().enumerate() {
            let c = vec2(x(k.t), cy);
            if c.x < lane.x - 8.0 || c.x > lane.r() + 8.0 {
                continue;
            }
            let key = name(ri, i);
            let hit = rect(c.x - 7.0, lane.y + 2.0, 14.0, lane.h - 4.0);
            let o = it.item(ui, ((ri, i), 0u8), &key, hit);
            if o.resp.pressed {
                *ui.state::<bool>(graph_press) = false;
            }
            let under = (k.t - self.head).abs() < 0.5;
            let (fill, border) = if o.dragging {
                (t.accent, None)
            } else if o.lit {
                (t.sel_edge, Some((hair, t.bg_app)))
            } else if under {
                (t.accent, None)
            } else if o.resp.hovered {
                (t.text_1, None)
            } else {
                (t.text_2, None)
            };
            Self::diamond(ui, c, k.interp, fill, border, k.off);
            if o.resp.hovered {
                let s = format!(
                    "{}  {}",
                    self.base.timecode(k.t.round() as i64),
                    row.param.as_ref().map_or_else(|| crate::num!("{:.3}", k.v), |p| p.0.fmt().full(k.v))
                );
                ui.set_hint(&s);
                ui.tooltip(&o.resp, &s, None, None);
            }
            let seg = format!("{}@{}", row.seg, k.t.round() as i64);
            let val = minus(&crate::num!("{:.3}", k.v));
            ui.node(o.resp.id, seg.as_str(), hit, Role::Key, row.name, |n| {
                n.value(val).flag(Flags::SELECTED, o.selected).flag(Flags::OFF, k.off);
                n.reset = true;
                n.min_hit = 14.0;
            });
        }
        // Neighbours outside of the view.
        for (left, on) in [(true, row.keys.iter().any(|k| x(k.t) < lane.x)), (false, row.keys.iter().any(|k| x(k.t) > lane.r()))] {
            if on {
                let (px, d) = if left { (lane.x + 3.0, 1.0) } else { (lane.r() - 3.0, -1.0) };
                ui.draw.polyline(&[vec2(px + 5.0 * d, cy - 4.5), vec2(px, cy), vec2(px + 5.0 * d, cy + 4.5)], 1.5, t.text_4, false);
            }
        }
    }
    fn group_row<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &mut Ui,
        it: &mut Items<K>,
        lane: Rect,
        ri: usize,
        v: &View,
        name: &dyn Fn(usize, usize) -> K,
    ) {
        let t = ui.theme;
        let depth = self.rows[ri].depth;
        let mut at: Vec<(f64, Vec<(usize, usize)>)> = vec![];
        for (r, row) in self.rows.iter().enumerate().skip(ri + 1).take_while(|(_, r)| r.depth > depth) {
            for (i, k) in row.keys.iter().enumerate() {
                match at.iter_mut().find(|a| (a.0 - k.t).abs() < 0.01) {
                    Some(a) => a.1.push((r, i)),
                    None => at.push((k.t, vec![(r, i)])),
                }
            }
        }
        for (n, (f, keys)) in at.iter().enumerate() {
            let c = vec2(v.sx(lane, *f), lane.cy());
            if c.x < lane.x - 8.0 || c.x > lane.r() + 8.0 {
                continue;
            }
            let ks: Vec<K> = keys.iter().map(|(r, i)| name(*r, *i)).collect();
            let hit = rect(c.x - 7.0, lane.y + 2.0, 14.0, lane.h - 4.0);
            let o = it.item(ui, ((ri, n), 1u8), &ks[0], hit);
            if (o.resp.pressed || o.resp.clicked) && it.selection().contains(&ks[0]) {
                for k in &ks {
                    it.selection_mut().add(k.clone());
                }
            }
            let lit = ks.iter().all(|k| it.selection().contains(k));
            let h = 4.0;
            let c2 = if lit { t.sel_edge } else { t.text_3 };
            ui.draw.poly(&[vec2(c.x, c.y - h), vec2(c.x + h, c.y), vec2(c.x, c.y + h), vec2(c.x - h, c.y)], Color::CLEAR, Some((1.0, c2)));
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn graph<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &mut Ui,
        it: &mut Items<K>,
        g: Rect,
        ri: usize,
        row: &KeyRow,
        v: &View,
        name: &dyn Fn(usize, usize) -> K,
        graph_press: Id,
        acts: &mut Vec<KeyAct>,
        shown: Shown,
    ) {
        let t = ui.theme;
        let hair = ui.draw.hair();
        ui.draw.rect(g, t.bg_well);
        let (lo, hi) = row.range;
        let y = |val: f32| g.b() - 8.0 - (val - lo) / (hi - lo).max(1e-6) * (g.h - 16.0);
        let x = |f: f64| v.sx(g, f);
        for i in 0..=3 {
            ui.draw.rect(rect(g.x, ui.draw.snap(g.b() - 8.0 - i as f32 / 3.0 * (g.h - 16.0)), g.w, hair), t.grat_2);
        }
        let color = if row.color.is_clear() { t.text_1 } else { row.color };
        let n = (g.w * ui.draw.scale * 0.5).ceil() as usize;
        let mut pts: Vec<Vec2> = Vec::with_capacity(n + 2 * row.keys.len() + 1);
        let value = |f: f64| row.at(f);
        let mut keys = row.keys.iter().filter(|k| !k.off && x(k.t) > g.x).peekable();
        for i in 0..=n {
            let px = g.x + i as f32 * g.w / n as f32;
            // Keys and the steps of hold segments are exact.
            while let Some(k) = keys.next_if(|k| x(k.t) <= px) {
                pts.push(vec2(x(k.t), y(value(k.t - 1e-3))));
                pts.push(vec2(x(k.t), y(k.v)));
            }
            pts.push(vec2(px, y(value(v.to_world(g, vec2(px, 0.0)).0))));
        }
        let hot = self.line(ui, g, ri, row, v, &pts, acts);
        ui.draw.polyline(&pts, if hot { 2.5 } else { 1.5 }, color, false);
        // why a diagonal does not move the other way
        if let Some((r, level, f, val)) = shown.filter(|s| s.0 == ri) {
            let _ = r;
            let (lx, ly) = (ui.draw.snap(x(f)), ui.draw.snap(y(val)));
            let line = if level { rect(g.x, ly, g.w, hair) } else { rect(lx, g.y, hair, g.h) };
            ui.draw.rect(line, t.accent);
            let tip = tr(if level { "ui.keep_time" } else { "ui.keep_value" });
            ui.node(ui.id_of(("kept", ri)), format!("kept.{}", row.seg), line, Role::Image, tip.text, |n| {
                n.value(if level { "level" } else { "upright" }.to_string());
            });
        }
        for (i, k) in row.keys.iter().enumerate() {
            let c = vec2(x(k.t), y(k.v));
            let key = name(ri, i);
            let sel = it.selection().contains(&key);
            if let (true, KeyInterp::Free, Some(b)) = (sel, k.interp, row.keys.get(i + 1)) {
                self.handles(ui, ri, row, i, k, b, &x, &y, acts);
            }
            if let (true, KeyInterp::Bezier, Some(b)) = (sel, k.interp, row.keys.get(i + 1)) {
                let e = vec2(x(b.t), y(b.v));
                for s in 0..2usize {
                    let (ex, ey) = (k.ease[s * 2], k.ease[s * 2 + 1]);
                    let p = vec2(c.x + (e.x - c.x) * ex, c.y + (e.y - c.y) * ey);
                    let from = if s == 0 { c } else { e };
                    ui.draw.line_butt(from, p, hair, t.text_3);
                    let hid = ui.id_of(("ease", ri)).child((i, s));
                    let o = ui.interact(rect(p.x - 8.0, p.y - 8.0, 16.0, 16.0), hid, Sense::CLICK | Sense::DRAG);
                    if o.drag_started && o.button == MouseButton::Left {
                        *ui.state::<([f32; 4], bool)>(hid) = (k.ease, false);
                    }
                    if o.dragging || o.drag_ended {
                        let (start, began) = *ui.state::<([f32; 4], bool)>(hid);
                        let fine = if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 };
                        let mut n = k.ease;
                        n[s * 2] = (n[s * 2] + o.delta.x * fine / (e.x - c.x).max(1.0)).clamp(0.0, 1.0);
                        if (e.y - c.y).abs() > 1.0 {
                            n[s * 2 + 1] = (n[s * 2 + 1] + o.delta.y * fine / (e.y - c.y)).clamp(-2.0, 3.0);
                        }
                        if ui.input.take(crate::core::Mods::NONE, crate::core::Key::Escape) {
                            ui.release();
                            acts.push(KeyAct::Ease { row: ri, index: i, ease: start, phase: EditPhase::Cancel });
                        } else if o.drag_ended {
                            acts.push(KeyAct::Ease { row: ri, index: i, ease: k.ease, phase: EditPhase::End });
                        } else if n != k.ease {
                            acts.push(KeyAct::Ease {
                                row: ri,
                                index: i,
                                ease: n,
                                phase: if began { EditPhase::Change } else { EditPhase::Begin },
                            });
                            ui.state::<([f32; 4], bool)>(hid).1 = true;
                        }
                    }
                    ui.draw.circle(p, if o.hovered { 4.0 } else { 3.0 }, if o.dragging { t.accent } else { t.text_2 });
                    let seg = format!("{}@{}.ease{s}", row.seg, k.t.round() as i64);
                    ui.node(hid, seg.as_str(), rect(p.x - 8.0, p.y - 8.0, 16.0, 16.0), Role::Key, tr("ui.arm").text, |n| {
                        n.min_hit = 14.0;
                    });
                }
            }
            let hit = rect(c.x - 8.0, c.y - 8.0, 16.0, 16.0);
            let o = it.item(ui, ((ri, i), 2u8), &key, hit);
            if o.resp.pressed {
                *ui.state::<bool>(graph_press) = true;
            }
            let fill = if o.dragging {
                t.accent
            } else if o.lit {
                t.sel_edge
            } else {
                color
            };
            Self::diamond(ui, c, k.interp, fill, Some((hair, t.bg_app)), k.off);
        }
    }
    /// The two handles of a free segment: drags change time and value, ⌥ (careful) finely.
    #[allow(clippy::too_many_arguments)]
    fn handles(&self, ui: &mut Ui, ri: usize, row: &KeyRow, i: usize, k: &KeyMark, b: &KeyMark, x: &dyn Fn(f64) -> f32, y: &dyn Fn(f32) -> f32, acts: &mut Vec<KeyAct>) {
        let t = ui.theme;
        let hair = ui.draw.hair();
        let (c, e) = (vec2(x(k.t), y(k.v)), vec2(x(b.t), y(b.v)));
        let per = (y(0.0) - y(1.0)).max(1e-6);
        for s in 0..2usize {
            let base = if s == 0 { k.v } else { b.v };
            let p = vec2(c.x + (e.x - c.x) * k.ease[s * 2], y(base + k.h[s]));
            ui.draw.line_butt(if s == 0 { c } else { e }, p, hair, t.text_3);
            let hid = ui.id_of(("handle", ri)).child((i, s));
            let hit = rect(p.x - 8.0, p.y - 8.0, 16.0, 16.0);
            let o = ui.interact(hit, hid, Sense::CLICK | Sense::DRAG);
            type Start = ([f32; 2], [f32; 2], bool);
            let now = ([k.ease[0], k.ease[2]], k.h);
            if o.drag_started && o.button == MouseButton::Left {
                *ui.state::<Start>(hid) = (now.0, now.1, false);
            }
            if o.dragging || o.drag_ended {
                let start = *ui.state::<Start>(hid);
                let fine = if grammar::careful(ui.input.mods) { grammar::FINE } else { 1.0 };
                let mut n = now;
                n.0[s] = (n.0[s] + o.delta.x * fine / (e.x - c.x).max(1.0)).clamp(0.0, 1.0);
                n.1[s] -= o.delta.y * fine / per;
                let act = |v: ([f32; 2], [f32; 2]), phase| KeyAct::Handles { row: ri, index: i, x: v.0, h: v.1, phase };
                if ui.input.take(crate::core::Mods::NONE, crate::core::Key::Escape) {
                    ui.release();
                    acts.push(act((start.0, start.1), EditPhase::Cancel));
                } else if o.drag_ended {
                    acts.push(act(now, EditPhase::End));
                } else if n != now {
                    acts.push(act(n, if start.2 { EditPhase::Change } else { EditPhase::Begin }));
                    ui.state::<Start>(hid).2 = true;
                }
            }
            ui.draw.circle(p, if o.hovered { 4.0 } else { 3.0 }, if o.dragging { t.accent } else { t.text_2 });
            let seg = format!("{}@{}.handle{s}", row.seg, k.t.round() as i64);
            ui.node(hid, seg.as_str(), hit, Role::Key, tr("ui.arm").text, |n| {
                n.min_hit = 14.0;
            });
        }
    }
    /// The line of a graph: pulled, it gives a new keyframe where it was pressed and carries it; a click is no edit; ⌥-click sets a keyframe there
    /// (G-20). True where the pointer is on it.
    #[allow(clippy::too_many_arguments)]
    fn line(&self, ui: &mut Ui, g: Rect, ri: usize, row: &KeyRow, v: &View, pts: &[Vec2], acts: &mut Vec<KeyAct>) -> bool {
        let id = ui.id_of(("line", ri));
        let st = *ui.state::<Pull>(id);
        let p = ui.input.mouse;
        let alt = grammar::makes_copy(ui.input.mods);
        let key_y = |k: &KeyMark| g.b() - 8.0 - (k.v - row.range.0) / (row.range.1 - row.range.0).max(1e-6) * (g.h - 16.0);
        let key_at = |p: Vec2| row.keys.iter().any(|k| (v.sx(g, k.t) - p.x).abs() <= 8.0 && (key_y(k) - p.y).abs() <= 8.0);
        let line_at = |p: Vec2| pts.windows(2).any(|w| seg_dist(p, w[0], w[1]) <= 6.0);
        let on_key = key_at(p);
        let near = g.contains(p) && !on_key && line_at(p);
        if !(near || st.live || ui.active() == id || alt && g.contains(p) && !on_key) {
            return false;
        }
        let o = ui.interact(g, id, Sense::CLICK | Sense::DRAG);
        let value_at = |y: f32| row.range.0 + (g.b() - 8.0 - y) / (g.h - 16.0) * (row.range.1 - row.range.0);
        ui.node(id, format!("line.{}", row.seg), g, Role::Curve, row.name, |n| n.reset = true);
        if o.hovered {
            ui.cursor(if row.locked.is_some() { crate::core::Cursor::NotAllowed } else { crate::core::Cursor::Crosshair });
            ui.set_hint(&match row.locked {
                Some(why) => why.to_string(),
                None => format!("{} · {}", row.name, tr("ui.line_hint")),
            });
        }
        if let Some(why) = row.locked {
            // what is said when it cannot be pulled
            if o.dragging || o.pressed || o.drag_started || o.clicked {
                ui.drag_plate(why, true);
                ui.set_hint(why);
            }
            return near;
        }
        if o.clicked {
            let f = v.to_world(g, p).0.round();
            if alt {
                let val = if near { row.at(f) } else { value_at(p.y) };
                acts.push(KeyAct::Add { row: ri, frame: f, value: val });
            } else if near {
                acts.push(KeyAct::Choose(ri));
            }
        }
        // (what counts is where it was pressed: a quick hand is far from the line when the pull begins)
        let on_line = line_at(o.origin);
        if o.drag_started && o.button == MouseButton::Left && (on_line && !key_at(o.origin) || alt) {
            let f = v.to_world(g, o.origin).0.clamp(self.range.0, self.range.1);
            *ui.state::<Pull>(id) = Pull {
                live: true,
                from: o.origin,
                frame: f,
                // of the line, or with ⌥ where it was pressed beside it
                value: if on_line { row.at(f) } else { value_at(o.origin.y) },
                span: (row.range.1 - row.range.0).max(1e-6),
                ..Default::default()
            };
        }
        let mut st = *ui.state::<Pull>(id);
        if st.live {
            if ui.input.take(crate::core::Mods::NONE, crate::core::Key::Escape) {
                ui.release();
                if st.began {
                    acts.push(KeyAct::Pull { row: ri, frame: st.last.0, value: st.last.1, phase: EditPhase::Cancel });
                }
                st.live = false;
            } else if o.drag_ended || !o.held && !o.dragging {
                if st.began {
                    acts.push(KeyAct::Pull { row: ri, frame: st.last.0, value: st.last.1, phase: EditPhase::End });
                }
                st.live = false;
            } else {
                let m = ui.input.mods;
                let (careful, stepped) = (grammar::careful(m), grammar::stepped(m));
                let hand = p - st.from;
                let d = if careful { vec2(hand.x * grammar::FINE, hand.y * grammar::FINE) } else { st.keep.step(hand) };
                let f = self.land(st.frame + d.x as f64 / v.zx, stepped, careful, v.zx).clamp(self.range.0, self.range.1).round();
                let val = st.value - d.y / (g.h - 16.0) * st.span;
                // (a hand that has not moved yet is a click)
                if (f, val) != st.last && (st.began || d.x != 0.0 || d.y != 0.0) {
                    st.last = (f, val);
                    acts.push(KeyAct::Pull { row: ri, frame: f, value: val, phase: if st.began { EditPhase::Change } else { EditPhase::Begin } });
                    st.began = true;
                }
                let s = crate::num!("{}  {:.3}", self.base.timecode(f as i64), val).replace('-', "\u{2212}");
                ui.drag_plate(&s, false);
                if let Some(level) = st.keep.axis.filter(|_| !careful) {
                    let line = if level { rect(g.x, ui.draw.snap(st.from.y), g.w, ui.draw.hair()) } else { rect(ui.draw.snap(st.from.x), g.y, ui.draw.hair(), g.h) };
                    ui.draw.rect(line, ui.theme.accent);
                    ui.node(ui.id_of(("keptpull", ri)), format!("kept.{}", row.seg), line, Role::Image, tr(if level { "ui.keep_time" } else { "ui.keep_value" }).text, |n| {
                n.value(if level { "level" } else { "upright" }.to_string());
            });
                }
            }
            *ui.state::<Pull>(id) = st;
        }
        near || st.live
    }
    fn add(&self, ui: &mut Ui, ri: usize, row: &KeyRow, frame: f64, acts: &mut Vec<KeyAct>) {
        if let Some(why) = row.locked {
            ui.drag_plate(why, true);
            ui.set_hint(why);
            return;
        }
        let f = frame.round();
        acts.push(KeyAct::Add { row: ri, frame: f, value: row.at(f) });
    }
    /// Brackets at both ends of several selected keys stretch them.
    #[allow(clippy::too_many_arguments)]
    fn brackets<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &mut Ui,
        head: Rect,
        area: Rect,
        v: &View,
        names: &[((usize, usize), K)],
        sel: &Selection<K>,
        st: &mut State<K>,
        acts: &mut Vec<KeyAct>,
    ) {
        let t = ui.theme;
        let picked: Vec<((usize, usize), K)> = names.iter().filter(|x| sel.contains(&x.1)).cloned().collect();
        let mark = |r: usize, i: usize| self.rows[r].keys[i];
        let (lo, hi) = picked.iter().fold((f64::MAX, f64::MIN), |a, ((r, i), _)| {
            let k = mark(*r, *i).t;
            (a.0.min(k), a.1.max(k))
        });
        if picked.len() < 2 || hi - lo < 0.5 {
            return;
        }
        ui.draw.push_clip(rect(head.x, head.y, head.w, area.b() - head.y));
        for (right, f) in [(false, lo), (true, hi)] {
            let x = v.sx(head, f) + if right { 5.0 } else { -5.0 };
            let hit = rect(x - 6.0, head.y, 12.0, head.h);
            let id = ui.id_of(if right { "stretchRight" } else { "stretchLeft" });
            let o = ui.interact(hit, id, Sense::CLICK | Sense::DRAG).cursor(ui, crate::core::Cursor::ResizeH);
            let d = if right { -3.0 } else { 3.0 };
            let c = if o.dragging {
                t.accent
            } else if o.hovered {
                t.text_1
            } else {
                t.text_2
            };
            ui.draw.polyline(
                &[vec2(x + d, head.y + 4.0), vec2(x, head.y + 4.0), vec2(x, head.b() - 4.0), vec2(x + d, head.b() - 4.0)],
                1.5,
                c,
                false,
            );
            if o.drag_started && o.button == MouseButton::Left {
                st.base = picked.iter().map(|((r, i), k)| DragKey { row: *r, index: *i, key: k.clone(), mark: mark(*r, *i) }).collect();
                st.stretch = Some((right, 0.0));
                st.began = false;
                st.last.clear();
            }
            if let Some((true_right, acc)) = st.stretch.filter(|s| s.0 == right) {
                let m = ui.input.mods;
                let acc = acc + o.delta.x as f64 / v.zx * if grammar::careful(m) { grammar::FINE as f64 } else { 1.0 };
                st.stretch = Some((true_right, acc));
                let (b0, b1) = st.base.iter().fold((f64::MAX, f64::MIN), |a, b| (a.0.min(b.mark.t), a.1.max(b.mark.t)));
                let (anchor, end) = if right { (b0, b1) } else { (b1, b0) };
                let to = self.land(end + acc, grammar::stepped(m), grammar::careful(m), v.zx);
                let k = ((to - anchor) / (end - anchor)).max(0.01);
                let keys: Vec<(usize, usize, f64, f32)> =
                    st.base.iter().map(|b| (b.row, b.index, (anchor + (b.mark.t - anchor) * k).round(), b.mark.v)).collect();
                if ui.input.take(crate::core::Mods::NONE, crate::core::Key::Escape) {
                    let back = st.base.iter().map(|b| (b.row, b.index, b.mark.t, b.mark.v)).collect();
                    ui.release();
                    if st.began {
                        acts.push(KeyAct::Move { keys: back, phase: EditPhase::Cancel, copy: false });
                    }
                    st.stretch = None;
                    st.base.clear();
                } else if o.drag_ended || (!o.held && !o.dragging) {
                    if st.began {
                        acts.push(KeyAct::Move { keys: st.last.clone(), phase: EditPhase::End, copy: false });
                    }
                    st.stretch = None;
                    st.base.clear();
                } else if keys != st.last {
                    st.last = keys.clone();
                    acts.push(KeyAct::Move { keys, phase: if st.began { EditPhase::Change } else { EditPhase::Begin }, copy: false });
                    st.began = true;
                    ui.drag_plate(&format!("{:.0} %", k * 100.0), false);
                }
            }
            ui.node(id, if right { "stretchRight" } else { "stretchLeft" }, hit, Role::Key, tr("ui.stretch").text, |n| {
                n.min_hit = 12.0;
            });
        }
        ui.draw.pop_clip();
    }
}

/// Distance of a point from a stretch of a line.
fn seg_dist(p: Vec2, a: Vec2, b: Vec2) -> f32 {
    let d = b - a;
    let l = d.x * d.x + d.y * d.y;
    let u = if l > 0.0 { (((p.x - a.x) * d.x + (p.y - a.y) * d.y) / l).clamp(0.0, 1.0) } else { 0.0 };
    (p - (a + d * u)).len()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interpolation() {
        let k = [
            KeyMark::new(0.0, 0.0, KeyInterp::Linear),
            KeyMark::new(10.0, 1.0, KeyInterp::Hold),
            KeyMark::new(20.0, 3.0, KeyInterp::Bezier),
            KeyMark::new(30.0, 5.0, KeyInterp::Linear),
        ];
        assert_eq!(lane_value(&k, 5.0), 0.5);
        assert_eq!(lane_value(&k, 15.0), 1.0);
        assert!((lane_value(&k, 25.0) - 4.0).abs() < 1e-3);
        assert_eq!(lane_value(&k, -5.0), 0.0);
        assert_eq!(lane_value(&k, 50.0), 5.0);
        assert!((ease_value([0.42, 0.0, 0.58, 1.0], 0.5) - 0.5).abs() < 1e-4);
        assert!((ease_value([0.0, 0.0, 1.0, 1.0], 0.3) - 0.3).abs() < 1e-3);
        // handles of its own: thirds of the way are a line, equal values make an arch
        let free = |v: f32, h: [f32; 2]| KeyMark { ease: [1.0 / 3.0, 0.0, 2.0 / 3.0, 0.0], h, ..KeyMark::new(0.0, v, KeyInterp::Free) };
        let line = [free(1.0, [1.0, -1.0]), KeyMark::new(10.0, 4.0, KeyInterp::Linear)];
        assert!((lane_value(&line, 5.0) - 2.5).abs() < 1e-3 && (lane_value(&line, 2.0) - 1.6).abs() < 1e-3);
        let arch = [free(1.0, [4.0, 4.0]), KeyMark::new(10.0, 1.0, KeyInterp::Linear)];
        assert!((lane_value(&arch, 5.0) - 4.0).abs() < 1e-3);
    }
}
