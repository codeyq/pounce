//! Curve editor (C-29 tone curves, C-30 hue curves). Points are objects in the application's selection (GT-1).
use super::ramp::Ramp;
use super::*;
use crate::color::Color;
use crate::core::value::quantize;
use crate::core::{CmdPhase, EditPhase, ItemEvent, Items, ItemsMove, ItemsOpts, Key, Mods, MouseButton, NavOpts, PopupOpts, Selection, Side, View, grammar};
use crate::i18n::{tr, trf};
use crate::render::Align;
use crate::theme::*;
use pn_base::{Rect, Vec2, rect, vec2};
use std::hash::Hash;

/// Gutter for the letters of the lines, and what keeps the end points off the corners.
const GUTTER: f32 = 14.0;
const INSET: f32 = 4.0;
/// Control point of a curve.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct CurvePoint {
    pub x: f32,
    pub y: f32,
    /// Skipped (`D`).
    pub off: bool,
}
impl From<[f32; 2]> for CurvePoint {
    fn from(p: [f32; 2]) -> Self {
        CurvePoint { x: p[0], y: p[1], off: false }
    }
}
/// Distance a point keeps from its neighbours.
pub const CURVE_GAP: f32 = 0.004;
/// Monotone cubic (Fritsch–Carlson) through the enabled points, flat beyond the ends; periodic curves wrap in 0..1.
pub fn curve_value(pts: &[CurvePoint], x: f32, periodic: bool, neutral: f32) -> f32 {
    let mut p: Vec<[f32; 2]> = pts.iter().filter(|p| !p.off).map(|p| [p.x, p.y]).collect();
    match p.len() {
        0 => return neutral,
        1 => return p[0][1],
        _ => {}
    }
    let mut x = x;
    if periodic {
        x = x.rem_euclid(1.0);
        let n = p.len();
        let mut v = vec![[p[n - 2][0] - 1.0, p[n - 2][1]], [p[n - 1][0] - 1.0, p[n - 1][1]]];
        v.extend_from_slice(&p);
        v.extend([[p[0][0] + 1.0, p[0][1]], [p[1][0] + 1.0, p[1][1]]]);
        v.dedup_by(|b, a| b[0] - a[0] < 1e-5);
        p = v;
    }
    let n = p.len();
    if x <= p[0][0] {
        return p[0][1];
    }
    if x >= p[n - 1][0] {
        return p[n - 1][1];
    }
    let slope = |i: usize| (p[i + 1][1] - p[i][1]) / (p[i + 1][0] - p[i][0]).max(1e-6);
    let tan = |i: usize| -> f32 {
        if i == 0 {
            return slope(0);
        }
        if i == n - 1 {
            return slope(n - 2);
        }
        let (a, b) = (slope(i - 1), slope(i));
        if a * b <= 0.0 {
            return 0.0;
        }
        let (h0, h1) = (p[i][0] - p[i - 1][0], p[i + 1][0] - p[i][0]);
        let (w1, w2) = (2.0 * h1 + h0, h1 + 2.0 * h0);
        (w1 + w2) / (w1 / a + w2 / b)
    };
    let i = p.partition_point(|q| q[0] <= x).clamp(1, n - 1) - 1;
    let h = (p[i + 1][0] - p[i][0]).max(1e-6);
    let t = (x - p[i][0]) / h;
    let (t2, t3) = (t * t, t * t * t);
    (2.0 * t3 - 3.0 * t2 + 1.0) * p[i][1]
        + (t3 - 2.0 * t2 + t) * h * tan(i)
        + (-2.0 * t3 + 3.0 * t2) * p[i + 1][1]
        + (t3 - t2) * h * tan(i + 1)
}
/// Move `which` points rigidly by `d` as far as neighbours and edges allow.
pub fn move_points(base: &[CurvePoint], which: &[usize], d: Vec2) -> Vec<CurvePoint> {
    let (mut lx, mut hx, mut ly, mut hy) = (-1f32, 1f32, -1f32, 1f32);
    for &i in which {
        let p = base[i];
        let left = (0..i).rev().find(|k| !which.contains(k)).map_or(0.0, |k| base[k].x + CURVE_GAP * (i - k) as f32);
        let right = (i + 1..base.len()).find(|k| !which.contains(k)).map_or(1.0, |k| base[k].x - CURVE_GAP * (k - i) as f32);
        lx = lx.max(left - p.x);
        hx = hx.min(right - p.x);
        ly = ly.max(-p.y);
        hy = hy.min(1.0 - p.y);
    }
    let d = vec2(d.x.clamp(lx.min(0.0), hx.max(0.0)), d.y.clamp(ly.min(0.0), hy.max(0.0)));
    let mut o = base.to_vec();
    for &i in which {
        o[i].x = quantize(base[i].x + d.x, 4).clamp(0.0, 1.0);
        o[i].y = quantize(base[i].y + d.y, 4).clamp(0.0, 1.0);
    }
    o
}
/// Insert a point keeping the list sorted and the points apart. Returns its index.
pub fn insert_point(pts: &mut Vec<CurvePoint>, p: CurvePoint) -> usize {
    let mut x = p.x.clamp(0.0, 1.0);
    for q in pts.iter() {
        if (q.x - x).abs() < CURVE_GAP {
            x = if q.x + CURVE_GAP <= 1.0 { q.x + CURVE_GAP } else { q.x - CURVE_GAP };
        }
    }
    let i = pts.partition_point(|q| q.x < x);
    pts.insert(i, CurvePoint { x, y: p.y.clamp(0.0, 1.0), off: p.off });
    i
}

/// What neutral means.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum CurveShape {
    /// The diagonal; no points = identity.
    #[default]
    Tone,
    /// The horizontal line at 0.5; no points = neutral.
    Flat,
    /// Same over a hue circle: x wraps.
    Hue,
}
impl CurveShape {
    pub fn neutral(self, x: f32) -> f32 {
        if self == CurveShape::Tone { x } else { 0.5 }
    }
}
/// One channel.
#[derive(Copy, Clone, Debug)]
pub struct CurveLine<'a> {
    pub key: &'a str,
    pub name: &'a str,
    /// Shown at the right end.
    pub letter: &'a str,
    pub color: Color,
    pub pts: &'a [CurvePoint],
    /// Address of the curve ("node:12/3.curves.y").
    pub addr: &'a str,
}
/// What the user did.
#[derive(Clone, Debug, PartialEq)]
pub enum CurveAct {
    Set {
        line: usize,
        pts: Vec<CurvePoint>,
        phase: EditPhase,
    },
    /// Another channel was pressed: edit it.
    Activate(usize),
    /// `R` with the curve as subject.
    Reset(usize),
}
/// Editor of one or more curves over the same axes.
pub struct CurveEditor<'a> {
    key: &'a str,
    lines: &'a [CurveLine<'a>],
    active: usize,
    shape: CurveShape,
    eval: Option<&'a dyn Fn(usize, f32) -> f32>,
    done: Option<&'a dyn Fn(usize, f32) -> f32>,
    hist: Option<&'a [f32]>,
    reference: Option<f32>,
    probe: Option<f32>,
    ramp: Option<Ramp>,
    y_ramp: bool,
}
/// A point that the press on the line makes and the drag carries.
#[derive(Clone)]
struct Made {
    /// The curve without it, for `Esc`.
    before: Vec<CurvePoint>,
    /// The curve with it.
    base: Vec<CurvePoint>,
    at: usize,
    travel: grammar::Travel,
}
#[derive(Clone, Default)]
struct State {
    /// The press in progress is on the active line: it makes a point, not a marquee.
    on_line: bool,
    made: Option<Made>,
    base: Vec<CurvePoint>,
    which: Vec<usize>,
    added: Vec<usize>,
    typing: Option<(usize, usize)>,
    zoom: f32,
    pan: Vec2,
    last: Vec<CurvePoint>,
}
impl<'a> CurveEditor<'a> {
    pub fn new(key: &'a str, lines: &'a [CurveLine<'a>], active: usize) -> Self {
        CurveEditor {
            key,
            lines,
            active: active.min(lines.len().saturating_sub(1)),
            shape: CurveShape::Tone,
            eval: None,
            done: None,
            hist: None,
            reference: None,
            probe: None,
            ramp: None,
            y_ramp: false,
        }
    }
    pub fn shape(mut self, s: CurveShape) -> Self {
        self.shape = s;
        self
    }
    /// The engine's evaluation, so that the line is what the picture gets: `f(line, x)`.
    pub fn eval(mut self, f: &'a dyn Fn(usize, f32) -> f32) -> Self {
        self.eval = Some(f);
        self
    }
    /// Histogram behind the curve, 0..1 per bin.
    /// What becomes of the active line, where that is not the line itself (a share of it): a hairline beside it.
    pub fn done(mut self, f: Option<&'a dyn Fn(usize, f32) -> f32>) -> Self {
        self.done = f;
        self
    }
    pub fn histogram(mut self, h: &'a [f32]) -> Self {
        self.hist = Some(h);
        self
    }
    /// Vertical line at mid grey.
    pub fn reference(mut self, x: f32) -> Self {
        self.reference = Some(x);
        self
    }
    /// Input value under the pointer in the viewer.
    pub fn probe(mut self, x: Option<f32>) -> Self {
        self.probe = x;
        self
    }
    /// Ramp strip below the canvas.
    pub fn ramp(mut self, r: Ramp) -> Self {
        self.ramp = Some(r);
        self
    }
    /// Hue bars at the y extremes (hue against hue).
    pub fn y_ramp(mut self) -> Self {
        self.y_ramp = true;
        self
    }
    fn value(&self, line: usize, x: f32) -> f32 {
        match self.eval {
            Some(f) => f(line, x),
            None => curve_value(self.lines[line].pts, x, self.shape == CurveShape::Hue, self.shape.neutral(x)),
        }
    }
    /// Points as edited: a tone curve without points shows its two end points.
    fn points(&self, line: usize) -> Vec<CurvePoint> {
        let p = self.lines[line].pts;
        if p.is_empty() && self.shape == CurveShape::Tone { vec![[0.0, 0.0].into(), [1.0, 1.0].into()] } else { p.to_vec() }
    }
    /// `key_of(line, index)` names a point in the application's selection.
    pub fn show<K: Clone + Eq + Hash + 'static>(
        self,
        ui: &mut Ui,
        r: Rect,
        sel: &mut Selection<K>,
        key_of: &dyn Fn(usize, usize) -> K,
    ) -> Vec<CurveAct> {
        ui.picture_well(r, |ui| self.body(ui, r, sel, key_of))
    }
    fn body<K: Clone + Eq + Hash + 'static>(
        self,
        ui: &mut Ui,
        r: Rect,
        sel: &mut Selection<K>,
        key_of: &dyn Fn(usize, usize) -> K,
    ) -> Vec<CurveAct> {
        let t = ui.theme;
        let mut acts = vec![];
        let mut area = r;
        let strip = self.ramp.map(|_| {
            let s = area.cut_b(8.0);
            area.cut_b(2.0);
            s
        });
        // the letters of the lines stand in a gutter beside the canvas
        let gutter = self.lines.iter().any(|l| !l.letter.is_empty());
        let mut well = area;
        if gutter {
            well.cut_r(GUTTER);
        }
        let well = ui.draw.snap_rect(well);
        // points at the ends do not cover the corners
        let area = if self.shape == CurveShape::Tone { ui.draw.snap_rect(well.inset(INSET)) } else { well };
        let id = ui.make_id(self.key);
        ui.push_scope_id(id, self.key);
        let mut st = ui.remove_state::<State>(id).unwrap_or_default();
        // View: 1 = whole curve, up to 8×.
        st.zoom = st.zoom.max(1.0);
        // (in a window with no room for it nothing is seen of it, and all of it has its place still)
        let (w, h) = (area.w.max(1.0) as f64, area.h.max(1.0) as f64);
        let mut v = View { x: st.pan.x as f64, y: st.pan.y as f64, zx: w * st.zoom as f64, zy: h * st.zoom as f64 };
        let o = NavOpts {
            axes: crate::core::Axes::Free,
            min: (w, h),
            max: (8.0 * w, 8.0 * h),
            content: Some(rect(0.0, 0.0, 1.0, 1.0)),
            pad: 0.0,
            ..Default::default()
        };
        ui.canvas("view", area, &mut v, &o);
        st.zoom = (v.zx / w) as f32;
        st.pan = vec2(v.x as f32, v.y as f32);
        let line = self.active;
        let pts = self.points(line);
        ui.draw.rect(well, t.bg_well);
        ui.draw.push_clip(area);
        self.backdrop(ui, area, &v);
        let at = |x: f32, y: f32| v.to_screen(area, (x as f64, 1.0 - y as f64));
        let opts = ItemsOpts { movable: true, verbs: true, create: true, marquee: !st.on_line, ..Default::default() };
        let range = |a: &K, b: &K| -> Vec<K> {
            let f = |k: &K| (0..pts.len()).position(|i| key_of(line, i) == *k).unwrap_or(0);
            let (a, b) = (f(a), f(b));
            (a.min(b)..=a.max(b)).map(|i| key_of(line, i)).collect()
        };
        let mut it = Items::begin(ui, "points", area, sel, &range, opts);
        let bg = it.bg;
        let hit_line = self.line_under(area, &v, ui.input.mouse);
        // On the line itself a press makes a point and drags it. `⌥` makes a new one anyway: the same on the line, and on empty canvas the point is
        // where the pointer is (G-20).
        let alt = grammar::makes_copy(ui.input.mods);
        if bg.pressed {
            let here = hit_line == Some(line) || alt && hit_line.is_none();
            st.on_line = here && bg.button == MouseButton::Left && !ui.input.mods.cmd() && !ui.input.mods.shift();
        } else if !bg.held && !bg.dragging && !bg.clicked && !bg.drag_ended && st.made.is_none() {
            st.on_line = false;
        }
        let ghost = bg.hovered && !bg.held && st.made.is_none() && hit_line == Some(line);
        if bg.hovered && (hit_line.is_some() || alt) {
            let points = hit_line == Some(line) || hit_line.is_none();
            ui.cursor(if points { crate::core::Cursor::Crosshair } else { crate::core::Cursor::Pointer });
            ui.set_hint(&match hit_line {
                Some(l) if l != line => format!("{} · {}", self.lines[l].name, tr("ui.curve_other")),
                _ => tr("ui.curve_hint").text.to_string(),
            });
        }
        for (i, l) in self.lines.iter().enumerate().filter(|(i, _)| *i != line) {
            self.stroke(ui, area, &v, i, ui.draw.hair(), l.color.alpha(0.45));
        }
        if let (Some(l), Some(f)) = (self.lines.get(line), self.done) {
            let pts = ui.draw.curve_points(area.x, area.r(), |px| v.sy(area, 1.0 - f(line, v.to_world(area, vec2(px, 0.0)).0 as f32) as f64));
            ui.draw.polyline(&pts, ui.draw.hair(), l.color.alpha(0.8), false);
        }
        if let Some(l) = self.lines.get(line) {
            self.stroke(ui, area, &v, line, 1.5, if ui.is_enabled() { l.color } else { t.text_4 });
        }
        if ghost {
            // where a press would set it
            let x = v.to_world(area, ui.input.mouse).0 as f32;
            let c = at(x.clamp(0.0, 1.0), self.value(line, x));
            ui.draw.circle_bordered(c, 3.5, Color::CLEAR, 1.0, self.lines[line].color);
        }
        ui.draw.pop_clip();
        self.letters(ui, area, well.r() + 2.0, &v);
        // Points on the edge are whole.
        ui.draw.push_clip(area.inset(-6.0));
        let mut cross = None;
        let mut late = None;
        for (i, p) in pts.iter().enumerate() {
            let k = key_of(line, i);
            let c = at(p.x, p.y);
            let o = it.item(ui, i, &k, rect(c.x - 7.0, c.y - 7.0, 14.0, 14.0));
            if o.dragging && o.resp.held {
                cross = Some((c, *p, true));
                late = Some((c, i, o.clone()));
            } else if o.resp.hovered && cross.is_none() {
                cross = Some((c, *p, false));
                late = Some((c, i, o.clone()));
            } else {
                self.point(ui, c, i, pts.len(), p, &o);
            }
            let val = crate::num!("{:.3} {:.3}", p.x, p.y);
            let addr = format!("{}[{i}]", self.lines[line].addr);
            let seg = format!("{}.{i}", self.lines[line].key);
            ui.node(o.resp.id, seg.as_str(), rect(c.x - 7.0, c.y - 7.0, 14.0, 14.0), Role::Key, tr("ui.point").text, |n| {
                n.value(val).flag(Flags::SELECTED, o.selected).flag(Flags::OFF, p.off);
                n.addr = addr;
                n.reset = true;
                n.min_hit = 14.0;
            });
        }
        if let Some((c, p, drag)) = cross {
            let hair = ui.draw.hair();
            ui.draw.push_clip(area);
            ui.draw.rect(rect(area.x, ui.draw.snap(c.y), area.w, hair), t.text_4.alpha(if drag { 1.0 } else { 0.5 }));
            ui.draw.rect(rect(ui.draw.snap(c.x), area.y, hair, area.h), t.text_4.alpha(if drag { 1.0 } else { 0.5 }));
            ui.draw.pop_clip();
            if let Some((c, i, o)) = late {
                self.point(ui, c, i, pts.len(), &pts[i], &o);
            }
            let s = crate::num!("{} {:.3} → {} {:.3}", tr("ui.input").text, p.x, tr("ui.output").text, p.y);
            if drag {
                // on the side with more room, off the line and off the letters
                let w = ui.draw.text.width(&s, N11).ceil() + 12.0;
                let left = c.x > area.cx();
                let x = if left { c.x - 12.0 - w } else { c.x + 12.0 };
                let y = if c.y > area.cy() { c.y - 12.0 - 20.0 } else { c.y + 12.0 };
                let plate = rect(x.clamp(area.x, (area.r() - w).max(area.x)), y, w, 20.0);
                ui.draw.rrect(plate, R3, t.bg_black);
                ui.draw.text_in(plate, &s, N11, t.text_1, Align::Center);
            } else {
                ui.set_hint(&s);
            }
        }
        let all = || (0..pts.len()).map(|i| key_of(line, i)).collect::<Vec<K>>();
        let nav = |lead: Option<&K>, _: i32, dy: i32| -> Option<K> {
            let n = pts.len() as i32;
            let i = (0..pts.len()).position(|i| lead == Some(&key_of(line, i)))? as i32;
            let k = match dy {
                i32::MIN => 0,
                i32::MAX => n - 1,
                d => (i + d).clamp(0, n - 1),
            };
            Some(key_of(line, k as usize))
        };
        let (events, moved) = it.end(ui, &all, &nav);
        ui.draw.pop_clip();
        // A press on the active line that is pulled carries a new point. A click changes nothing: a point on a bent line would bend it a little.
        let new_point = |ui: &Ui, pos: Vec2| {
            let w = v.to_world(area, pos);
            let x = (w.0 as f32).clamp(0.0, 1.0);
            let on = self.line_under(area, &v, pos) == Some(line) || !grammar::makes_copy(ui.input.mods);
            let y = if on { self.value(line, x) } else { 1.0 - w.1 as f32 };
            let mut n = pts.clone();
            let i = insert_point(&mut n, CurvePoint { x: quantize(x, 4), y: quantize(y.clamp(0.0, 1.0), 4), off: false });
            (n, i)
        };
        if st.on_line {
            if bg.drag_started {
                let (n, i) = new_point(ui, bg.origin);
                sel.replace(key_of(line, i));
                st.made = Some(Made { before: pts.clone(), base: n, at: i, travel: Default::default() });
            }
        }
        if let Some(mut m) = st.made.take() {
            let cancel = ui.input.take(Mods::NONE, Key::Escape);
            if cancel {
                ui.release();
                sel.clear();
                acts.push(CurveAct::Set { line, pts: m.before.clone(), phase: EditPhase::Cancel });
                st.on_line = false;
            } else {
                // what the pointer went before the drag counted is part of it
                m.travel.add(if bg.drag_started { bg.total } else { bg.delta }, ui.input.mods);
                let d = vec2((m.travel.total.x as f64 / v.zx) as f32, (-m.travel.total.y as f64 / v.zy) as f32);
                let n = move_points(&m.base, &[m.at], d);
                let end = bg.drag_ended || (!bg.held && !bg.dragging);
                let phase = if bg.drag_started { EditPhase::Begin } else if end { EditPhase::End } else { EditPhase::Change };
                acts.push(CurveAct::Set { line, pts: n, phase });
                if end {
                    st.on_line = false;
                } else {
                    st.made = Some(m);
                }
            }
            ui.relayout();
        }
        // Pressing on the line of another channel makes it the active one.
        if bg.pressed && bg.button == MouseButton::Left {
            if let Some(l) = hit_line.filter(|l| *l != line) {
                acts.push(CurveAct::Activate(l));
            }
        }
        // Pressing on a line makes its curve the subject.
        if bg.clicked && !grammar::makes_copy(ui.input.mods) {
            if let Some(l) = hit_line {
                if l != line {
                    acts.push(CurveAct::Activate(l));
                }
                ui.choose_subject(self.lines[l].addr);
            }
        }
        let is = |s: &Selection<K>| (0..pts.len()).filter(|i| s.contains(&key_of(line, *i))).collect::<Vec<usize>>();
        let menu = id.child("menu");
        for e in events {
            match e {
                ItemEvent::Create(p) => {
                    if hit_line.is_none_or(|l| l == line) {
                        let (n, i) = new_point(ui, p);
                        sel.replace(key_of(line, i));
                        acts.push(CurveAct::Set { line, pts: n, phase: EditPhase::Once });
                    }
                }
                // a point is an object: a double-click opens it, x and y for typing (GT-2)
                ItemEvent::Open(k) | ItemEvent::Rename(k) => {
                    st.typing = (0..pts.len()).find(|i| key_of(line, *i) == k).map(|i| (line, i));
                    ui.open_popup(id.child("type"), id);
                }
                ItemEvent::Menu(Some(_), _) => ui.open_context_menu(menu),
                ItemEvent::Verb(c) => self.verb(ui, &c, line, &pts, &is(sel), sel, key_of, &mut acts),
                _ => {}
            }
        }
        let lead = is(sel).first().copied();
        if let Some(i) = lead {
            let (name, addr) = (crate::num!("{:.3}, {:.3}", pts[i].x, pts[i].y), format!("{}[{i}]", self.lines[line].addr));
            let off = pts[i].off;
            let avail = |c: &str| match c {
                "object.removeClose" => Err(tr("ui.not_for_point").text.to_string()),
                _ => Ok(()),
            };
            let verb = ui.context_menu_at(menu, || Menu::object(tr("ui.point").text, &name, &addr, &avail, Menu::new()));
            let _ = off;
            if let Some(c) = verb {
                if c == "object.edit" || c == "object.open" {
                    st.typing = Some((line, i));
                    ui.open_popup(id.child("type"), id);
                } else {
                    self.verb(ui, &c, line, &pts, &is(sel), sel, key_of, &mut acts);
                }
            }
        }
        if let Some(m) = moved {
            self.drag(&m, &v, line, &pts, sel, key_of, &mut st, &mut acts);
        }
        // `R` with the curve as subject.
        for (i, l) in self.lines.iter().enumerate() {
            if ui.subject() == l.addr && !l.addr.is_empty() {
                ui.mark_subject();
                if matches!(ui.peek_command(), Some(("object.reset", CmdPhase::Press))) {
                    ui.any_command();
                    acts.push(CurveAct::Reset(i));
                }
            }
        }
        self.typing(ui, id, area, &v, &pts, &mut st, &mut acts);
        if let (Some(s), Some(rp)) = (strip, self.ramp) {
            ui.draw.push_clip(s);
            let x0 = v.sx(area, 0.0);
            rp.paint(ui, rect(x0, s.y, (v.zx) as f32, s.h), 0.0, false);
            ui.draw.pop_clip();
        }
        *ui.state::<State>(id) = st;
        ui.pop_scope();
        let subj = self.lines.get(line).map_or("", |l| l.addr);
        let name = self.lines.get(line).map_or("", |l| l.name);
        let n_pts = pts.len();
        ui.node(id, self.key, area, Role::Curve, name, |n| {
            n.value(trf("ui.n_points", &[("n", &n_pts.to_string())]));
            n.addr = subj.into();
            n.reset = true;
        });
        acts
    }
    fn backdrop(&self, ui: &mut Ui, area: Rect, v: &View) {
        let t = ui.theme;
        let hair = ui.draw.hair();
        let sx = |x: f32| v.sx(area, x as f64);
        let sy = |y: f32| v.sy(area, 1.0 - y as f64);
        if let Some(h) = self.hist.filter(|h| h.len() > 1) {
            let step = v.zx as f32 / h.len() as f32;
            let b = sy(0.0);
            let pts: Vec<(f32, f32)> = h.iter().map(|x| (b - x.clamp(0.0, 1.0) * v.zy as f32 * 0.96, b)).collect();
            let c = match self.lines.get(self.active) {
                Some(l) if l.color != t.ch_y => l.color.alpha(0.18),
                _ => t.hist_fill,
            };
            ui.draw.area(sx(0.0), step, &pts, c);
        }
        let cols = if self.shape == CurveShape::Hue { 6 } else { 4 };
        for i in 1..cols {
            ui.draw.rect(rect(ui.draw.snap(sx(i as f32 / cols as f32)), area.y, hair, area.h), t.grat_2);
        }
        for i in 1..4 {
            ui.draw.rect(rect(area.x, ui.draw.snap(sy(i as f32 / 4.0)), area.w, hair), t.grat_2);
        }
        if self.shape == CurveShape::Tone {
            ui.draw.line(vec2(sx(0.0), sy(0.0)), vec2(sx(1.0), sy(1.0)), hair, t.grat_1);
        } else {
            ui.draw.rect(rect(area.x, ui.draw.snap(sy(0.5)), area.w, hair), t.grat_1);
        }
        if let Some(x) = self.reference {
            ui.draw.rect(rect(ui.draw.snap(sx(x)), area.y, hair, area.h), t.grat_ref);
        }
        if self.y_ramp {
            // Where an output of ±60° leads.
            for (y, d) in [(area.y, 1.0 / 6.0), (area.b() - 4.0, -1.0 / 6.0)] {
                let stops: Vec<(f32, Color)> = (0..=24).map(|i| (i as f32 / 24.0, super::ramp::hue_color(i as f32 / 24.0 + d))).collect();
                ui.draw.gradient(rect(sx(0.0), y, v.zx as f32, 4.0), 0.0, false, &stops);
            }
        }
        if let Some(x) = self.probe {
            let x = ui.draw.snap(sx(x));
            ui.draw.dashed(vec2(x, area.y), vec2(x, area.b()), hair, t.text_2, 4.0, 3.0, 0.0);
        }
    }
    fn stroke(&self, ui: &mut Ui, area: Rect, v: &View, line: usize, w: f32, c: Color) {
        let pts = ui.draw.curve_points(area.x, area.r(), |px| {
            let x = v.to_world(area, vec2(px, 0.0)).0 as f32;
            v.sy(area, 1.0 - self.value(line, x) as f64)
        });
        ui.draw.polyline(&pts, w, c, false);
    }
    fn letters(&self, ui: &mut Ui, area: Rect, x: f32, v: &View) {
        let mut used: Vec<f32> = vec![];
        let wx = v.to_world(area, vec2(area.r() - 2.0, 0.0)).0 as f32;
        for (i, l) in self.lines.iter().enumerate().filter(|(_, l)| !l.letter.is_empty()) {
            let mut y = v.sy(area, 1.0 - self.value(i, wx) as f64).clamp(area.y + 6.0, area.b() - 6.0);
            while used.iter().any(|u| (u - y).abs() < 11.0) && y < area.b() - 8.0 {
                y += 11.0;
            }
            used.push(y);
            let c = l.color;
            ui.draw.text_in(rect(x, y - 7.0, GUTTER - 2.0, 14.0), l.letter, N10, c, Align::Left);
        }
    }
    fn point(&self, ui: &mut Ui, c: Vec2, i: usize, n: usize, p: &CurvePoint, o: &crate::core::ItemOut) {
        let t = ui.theme;
        let col = if ui.is_enabled() { self.lines[self.active].color } else { t.text_4 };
        let hair = ui.draw.hair();
        let d = if o.resp.hovered || o.dragging { 9.0 } else { 7.0 };
        let end = self.shape != CurveShape::Hue && (i == 0 || i + 1 == n);
        let (fill, border, bw) = if o.dragging {
            (t.accent, t.accent, hair)
        } else if o.lit {
            (col, t.sel_edge, hair.max(1.0))
        } else {
            (t.bg_well, col, 1.5)
        };
        if p.off {
            // Skipped points stay, hollow and dashed.
            ui.draw.dashed_rect(rect(c.x - d * 0.5, c.y - d * 0.5, d, d), 1.0, if o.lit { t.sel_edge } else { col }, 2.0, 2.0, 0.0);
            return;
        }
        if end {
            let r = rect(c.x - d * 0.5, c.y - d * 0.5, d, d);
            ui.draw.boxed_free(r, &crate::render::BoxStyle::new(fill).border(bw, border));
        } else {
            ui.draw.circle_bordered(c, d * 0.5, fill, bw, border);
        }
    }
    /// Line within reach of the pointer, the active one first.
    fn line_under(&self, area: Rect, v: &View, p: Vec2) -> Option<usize> {
        if !area.contains(p) {
            return None;
        }
        let x = v.to_world(area, p).0 as f32;
        let d = |i: usize| (v.sy(area, 1.0 - self.value(i, x) as f64) - p.y).abs();
        let reach = |i: usize| {
            // Steep parts: measure across as well.
            let x2 = v.to_world(area, vec2(p.x + 2.0, 0.0)).0 as f32;
            let k = ((self.value(i, x2) - self.value(i, x)) * v.zy as f32 / 2.0).abs();
            d(i) / (1.0 + k * k).sqrt()
        };
        let order = std::iter::once(self.active).chain((0..self.lines.len()).filter(|i| *i != self.active));
        order.filter(|i| *i < self.lines.len()).find(|i| reach(*i) <= 6.0)
    }
    #[allow(clippy::too_many_arguments)]
    fn drag<K: Clone + Eq + Hash + 'static>(
        &self,
        m: &ItemsMove<K>,
        v: &View,
        line: usize,
        pts: &[CurvePoint],
        sel: &mut Selection<K>,
        key_of: &dyn Fn(usize, usize) -> K,
        st: &mut State,
        acts: &mut Vec<CurveAct>,
    ) {
        let index = |k: &K| (0..pts.len()).position(|i| key_of(line, i) == *k);
        if m.phase == EditPhase::Begin {
            st.base = pts.to_vec();
            st.which = (0..pts.len()).filter(|i| sel.contains(&key_of(line, *i))).collect();
            st.added.clear();
            st.last = pts.to_vec();
        }
        if st.which.is_empty() {
            return;
        }
        match m.phase {
            EditPhase::Cancel => acts.push(CurveAct::Set { line, pts: st.base.clone(), phase: EditPhase::Cancel }),
            EditPhase::End => {
                if !st.added.is_empty() {
                    sel.set(st.added.iter().map(|i| key_of(line, *i)));
                    sel.lead = st.added.last().map(|i| key_of(line, *i));
                }
                acts.push(CurveAct::Set { line, pts: st.last.clone(), phase: EditPhase::End });
            }
            _ => {
                let mut d = vec2((m.total.x as f64 / v.zx) as f32, (-m.total.y as f64 / v.zy) as f32);
                let grabbed = index(&m.grabbed).filter(|i| st.which.contains(i)).unwrap_or(st.which[0]).min(st.base.len() - 1);
                if m.stepped {
                    let g = st.base[grabbed];
                    let land = |x: f32| (x * 8.0).round() / 8.0;
                    if d.x != 0.0 {
                        d.x = land(g.x + d.x) - g.x;
                    }
                    if d.y != 0.0 {
                        d.y = land(g.y + d.y) - g.y;
                    }
                }
                let n = if m.copy {
                    let mut n = st.base.clone();
                    st.added.clear();
                    for i in &st.which {
                        let p = st.base[*i];
                        let k = insert_point(
                            &mut n,
                            CurvePoint { x: quantize(p.x + d.x, 4), y: quantize((p.y + d.y).clamp(0.0, 1.0), 4), off: p.off },
                        );
                        for a in st.added.iter_mut().filter(|a| **a >= k) {
                            *a += 1;
                        }
                        st.added.push(k);
                    }
                    n
                } else {
                    st.added.clear();
                    move_points(&st.base, &st.which, d)
                };
                if n != st.last || m.phase == EditPhase::Begin {
                    st.last = n.clone();
                    acts.push(CurveAct::Set { line, pts: n, phase: m.phase });
                }
            }
        }
    }
    #[allow(clippy::too_many_arguments)]
    fn verb<K: Clone + Eq + Hash + 'static>(
        &self,
        ui: &mut Ui,
        c: &str,
        line: usize,
        pts: &[CurvePoint],
        which: &[usize],
        sel: &mut Selection<K>,
        key_of: &dyn Fn(usize, usize) -> K,
        acts: &mut Vec<CurveAct>,
    ) {
        if which.is_empty() {
            return;
        }
        let mut n = pts.to_vec();
        match c {
            "object.remove" | "object.removeClose" => {
                let keep: Vec<CurvePoint> = n.iter().enumerate().filter(|(i, _)| !which.contains(i)).map(|(_, p)| *p).collect();
                n = keep;
                sel.clear();
            }
            "object.enable" => {
                let on = which.iter().all(|i| n[*i].off);
                which.iter().for_each(|i| n[*i].off = !on);
            }
            "object.reset" => which.iter().for_each(|i| n[*i].y = self.shape.neutral(n[*i].x)),
            "object.copy" | "object.cut" => {
                let s: Vec<String> = which.iter().map(|i| format!("{:.4} {:.4}", pts[*i].x, pts[*i].y)).collect();
                ui.plat.set_clipboard_text(&s.join("\n"));
                if c == "object.copy" {
                    return;
                }
                n = n.iter().enumerate().filter(|(i, _)| !which.contains(i)).map(|(_, p)| *p).collect();
                sel.clear();
            }
            "object.paste" | "object.duplicate" => {
                let new: Vec<CurvePoint> = if c == "object.paste" {
                    let s = ui.plat.clipboard_text().unwrap_or_default();
                    s.lines()
                        .filter_map(|l| {
                            let mut f = l.split_whitespace().filter_map(|x| x.parse::<f32>().ok());
                            Some(CurvePoint { x: f.next()?, y: f.next()?, off: false })
                        })
                        .collect()
                } else {
                    which.iter().map(|i| CurvePoint { x: pts[*i].x + 0.02, ..pts[*i] }).collect()
                };
                if new.is_empty() {
                    ui.set_hint(tr("ui.wrong_type").text);
                    return;
                }
                let mut at = vec![];
                for mut p in new {
                    // where a point stands already the new one stands beside it
                    while n.iter().any(|q| (q.x - p.x).abs() < 0.01) && p.x < 1.0 {
                        p.x += 0.02;
                    }
                    p.x = p.x.min(1.0);
                    let k = insert_point(&mut n, p);
                    at.iter_mut().filter(|a| **a >= k).for_each(|a| *a += 1);
                    at.push(k);
                }
                sel.set(at.iter().map(|i| key_of(line, *i)));
                sel.lead = at.last().map(|i| key_of(line, *i));
            }
            "object.nudgeBack"
            | "object.nudgeForward"
            | "object.nudgeBackFine"
            | "object.nudgeForwardFine"
            | "object.nudgeBackStepped"
            | "object.nudgeForwardStepped" => {
                let k = if c.ends_with("Fine") {
                    0.0001
                } else if c.ends_with("Stepped") {
                    0.125
                } else {
                    0.001
                };
                n = move_points(pts, which, vec2(0.0, if c.contains("Back") { -k } else { k }));
            }
            "object.pasteOnto" => {
                // the height of the point on the clipboard
                let s = ui.plat.clipboard_text().unwrap_or_default();
                let y = s.lines().next().and_then(|l| l.split_whitespace().nth(1)).and_then(|y| y.parse::<f32>().ok());
                match y {
                    Some(y) => which.iter().for_each(|i| n[*i].y = y.clamp(0.0, 1.0)),
                    None => return ui.set_hint(tr("ui.wrong_type").text),
                }
            }
            "object.address" => {
                let s: Vec<String> = which.iter().map(|i| format!("{}[{i}]", self.lines[line].addr)).collect();
                ui.plat.set_clipboard_text(&s.join("\n"));
                return;
            }
            _ => return,
        }
        if n != pts {
            acts.push(CurveAct::Set { line, pts: n, phase: EditPhase::Once });
            ui.relayout();
        }
    }
    /// Popover with x and y of a point.
    #[allow(clippy::too_many_arguments)]
    fn typing(&self, ui: &mut Ui, id: Id, area: Rect, v: &View, pts: &[CurvePoint], st: &mut State, acts: &mut Vec<CurveAct>) {
        const X: ParamDesc = ParamDesc::float("x", "X").range(0.0, 1.0).decimals(3);
        const Y: ParamDesc = ParamDesc::float("y", "Y").range(0.0, 1.0).decimals(3);
        let pid = id.child("type");
        let Some((line, i)) = st.typing.filter(|(l, i)| *l == self.active && *i < pts.len()) else { return };
        let p = pts[i];
        let c = v.to_screen(area, (p.x as f64, 1.0 - p.y as f64));
        let anchor = rect(c.x - 5.0, c.y - 5.0, 10.0, 10.0);
        let nx = self.shape.neutral(p.x);
        ui.popup(pid, &PopupOpts::new(anchor, 148.0).side(Side::Below).align(0.5), |ui| {
            let (mut x, mut y) = (p.x, p.y);
            ui.gap(2.0);
            let a = ui.param_look(Place::Fill, ParamLook::Inline, &X.def(p.x), &mut x);
            let b = ui.param_look(Place::Fill, ParamLook::Inline, &Y.def(nx), &mut y);
            if a.changed || b.changed || a.ended || b.ended {
                let mut n = move_points(pts, &[i], vec2(x - p.x, y - p.y));
                let phase = match (a.began || b.began, a.ended || b.ended, a.cancelled || b.cancelled) {
                    (_, _, true) => EditPhase::Cancel,
                    (true, true, _) => EditPhase::Once,
                    (true, false, _) => EditPhase::Begin,
                    (false, true, _) => EditPhase::End,
                    _ => EditPhase::Change,
                };
                n[i].x = n[i].x.clamp(0.0, 1.0);
                acts.push(CurveAct::Set { line, pts: n, phase });
            }
        });
        if !ui.popup_open(pid) {
            st.typing = None;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn p(v: &[[f32; 2]]) -> Vec<CurvePoint> {
        v.iter().map(|x| (*x).into()).collect()
    }
    #[test]
    fn evaluation_interpolates_and_is_monotone() {
        let c = p(&[[0.0, 0.0], [0.25, 0.1], [0.5, 0.6], [1.0, 1.0]]);
        for q in &c {
            assert!((curve_value(&c, q.x, false, 0.0) - q.y).abs() < 1e-5);
        }
        let mut last = -1.0;
        for i in 0..=1000 {
            let y = curve_value(&c, i as f32 / 1000.0, false, 0.0);
            assert!(y >= last - 1e-6);
            last = y;
        }
        // Flat beyond the end points, identity without points, wrapping for hue.
        let e = p(&[[0.2, 0.3], [0.8, 0.9]]);
        assert_eq!(curve_value(&e, 0.0, false, 0.0), 0.3);
        assert_eq!(curve_value(&e, 1.0, false, 0.0), 0.9);
        assert_eq!(curve_value(&[], 0.4, false, 0.4), 0.4);
        let h = p(&[[0.1, 0.5], [0.3, 0.9], [0.8, 0.2]]);
        assert!((curve_value(&h, 0.0, true, 0.5) - curve_value(&h, 0.99999, true, 0.5)).abs() < 1e-3);
        // A skipped point has no effect.
        let mut s = c.clone();
        s[1].off = true;
        assert_eq!(curve_value(&s, 0.25, false, 0.0), curve_value(&[c[0], c[2], c[3]], 0.25, false, 0.0));
    }
    #[test]
    fn points_never_pass_each_other() {
        let c = p(&[[0.0, 0.0], [0.5, 0.5], [0.6, 0.7], [1.0, 1.0]]);
        let n = move_points(&c, &[1], vec2(0.4, 0.2));
        assert!((n[1].x - (0.6 - CURVE_GAP)).abs() < 1e-3 && (n[1].y - 0.7).abs() < 1e-3);
        // A group keeps its shape and stops together.
        let n = move_points(&c, &[1, 2], vec2(0.9, -0.9));
        assert!(((n[2].x - n[1].x) - 0.1).abs() < 1e-3 && ((n[2].y - n[1].y) - 0.2).abs() < 1e-3);
        assert!(n[2].x < 1.0 && n[1].y >= 0.0);
        let mut k = c.clone();
        let i = insert_point(&mut k, CurvePoint { x: 0.5, y: 0.1, off: false });
        assert!(k.windows(2).all(|w| w[1].x - w[0].x >= CURVE_GAP - 1e-5));
        assert_eq!(k[i].y, 0.1);
    }
}
