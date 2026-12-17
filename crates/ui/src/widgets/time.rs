//! Time axes: ruler (6.2), playhead (6.3), overview strip (6.9). Positions are frames; `View` maps them (`zx` = points per frame).
use super::*;
use crate::color::Color;
use crate::core::grammar;
use crate::core::{Cursor, EditPhase, Key, Mods, MouseButton, Sense, View};
use crate::i18n::tr;
use crate::render::Align;
use crate::theme::*;
use pn_base::{FrameRate, Rect, Vec2, rect, vec2};

/// Rate and numbering of a time axis.
#[derive(Copy, Clone, Debug)]
pub struct TimeBase {
    pub rate: FrameRate,
    pub drop: bool,
    /// Timecode of frame 0, in frames.
    pub start: i64,
}
impl TimeBase {
    pub fn new(rate: FrameRate) -> Self {
        TimeBase { rate, drop: false, start: 0 }
    }
    pub fn timecode(&self, frame: i64) -> String {
        self.rate.timecode(frame + self.start, self.drop).replace('-', "−")
    }
}
/// Frames between labels and between ticks, and how many ticks form a medium one.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RulerSteps {
    pub major: i64,
    pub minor: i64,
}
/// Steps for a scale of `ppf` points per frame (6.2).
pub fn ruler_steps(rate: FrameRate, ppf: f64) -> RulerSteps {
    let fps = rate.nominal();
    let mut c: Vec<i64> = vec![1, 2, 5, 10];
    c.push(fps / 2);
    c.extend([1, 2, 5, 10, 15, 30].map(|s| s * fps));
    c.extend([1, 2, 5, 10, 15, 30].map(|m| m * 60 * fps));
    c.push(3600 * fps);
    c.sort();
    let major = c
        .into_iter()
        .filter(|s| *s > 0)
        .find(|s| *s as f64 * ppf >= 96.0)
        .unwrap_or(3600 * fps * ((96.0 / (3600.0 * fps as f64 * ppf)).ceil() as i64).max(1));
    if ppf >= 12.0 {
        return RulerSteps { major, minor: 1 };
    }
    let div = [fps, 10, 5, 4, 2].into_iter().filter(|d| *d > 0 && major % d == 0 && (major / d) as f64 * ppf >= 7.0).max().unwrap_or(1);
    RulerSteps { major, minor: major / div }
}
/// What a drag on an axis asks for.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Seek {
    /// Fractional frame under the (possibly slowed) pointer; stepped drags are on a target.
    pub frame: f64,
    pub phase: EditPhase,
}
#[derive(Copy, Clone, Debug, Default)]
pub struct RulerOut {
    pub seek: Option<Seek>,
    /// New in and out while an ear or the band is dragged; out is exclusive.
    pub marks: Option<(i64, i64, EditPhase)>,
    /// Right press on the axis (frame).
    pub menu: Option<f64>,
    /// Pointer position on the axis, for the skimmer.
    pub hover: Option<f64>,
}
/// Cached or caching stretch of the render cache line.
#[derive(Copy, Clone, Debug)]
pub struct CacheSpan {
    pub from: i64,
    pub to: i64,
    pub done: bool,
}
/// Time ruler.
pub struct Ruler<'a> {
    key: &'a str,
    base: TimeBase,
    view: View,
    marks: Option<(i64, i64)>,
    /// In and out that somebody else draws: outside of them the axis is dark.
    range: (Option<i64>, Option<i64>),
    targets: &'a [i64],
    cache: &'a [CacheSpan],
    head: Option<i64>,
    len: Option<i64>,
    signs: &'a [Rect],
}
#[derive(Default, Clone, Copy)]
struct DragState {
    live: bool,
    which: u8,
    acc: f64,
    start: (i64, i64),
    began: bool,
}
impl<'a> Ruler<'a> {
    pub fn new(key: &'a str, base: TimeBase, view: View) -> Self {
        Ruler { key, base, view, marks: None, range: (None, None), targets: &[], cache: &[], head: None, len: None, signs: &[] }
    }
    /// In and out (exclusive) frames.
    pub fn marks(mut self, m: Option<(i64, i64)>) -> Self {
        self.marks = m;
        self
    }
    /// The axis is dark before and behind these frames.
    pub fn range(mut self, from: Option<i64>, to: Option<i64>) -> Self {
        self.range = (from, to);
        self
    }
    /// Frames a ⌘-drag lands on: edits, markers, marks, keyframes.
    pub fn targets(mut self, t: &'a [i64]) -> Self {
        self.targets = t;
        self
    }
    pub fn cache(mut self, c: &'a [CacheSpan]) -> Self {
        self.cache = c;
        self
    }
    /// Playhead frame, for the frame hint.
    pub fn head(mut self, f: i64) -> Self {
        self.head = Some(f);
        self
    }
    /// What stands on the ruler, drawn by somebody else over it: a label that one of them would cover is left out (the ticks stay).
    pub fn signs(mut self, v: &'a [Rect]) -> Self {
        self.signs = v;
        self
    }
    /// Length of the timeline: dragging stops there.
    pub fn len(mut self, n: i64) -> Self {
        self.len = Some(n);
        self
    }
    pub fn show(self, ui: &mut Ui, r: Rect) -> RulerOut {
        let t = ui.theme;
        let r = ui.draw.snap_rect(r);
        let v = self.view;
        let ppf = v.zx;
        let mut out = RulerOut::default();
        let id = ui.make_id(self.key);
        ui.push_scope_id(id, self.key);
        let hair = ui.draw.hair();
        ui.draw.push_scroll_clip(r);
        ui.draw.rect(r, t.bg_lane);
        let x = |f: f64| v.sx(r, f);
        let dark = self.marks.map_or(self.range, |(a, b)| (Some(a), Some(b)));
        if let Some(xa) = dark.0.map(|a| ui.draw.snap(x(a as f64))).filter(|xa| *xa > r.x) {
            ui.draw.rect(rect(r.x, r.y, xa - r.x, r.h), t.bg_app);
        }
        if let Some(xb) = dark.1.map(|b| ui.draw.snap(x(b as f64))).filter(|xb| *xb < r.r()) {
            ui.draw.rect(rect(xb, r.y, r.r() - xb, r.h), t.bg_app);
        }
        self.ticks(ui, r, dark);
        ui.draw.rect(rect(r.x, r.b() - hair, r.w, hair), t.bg_app);
        for c in self.cache {
            let (a, b) = (x(c.from as f64).max(r.x), x(c.to as f64).min(r.r()));
            if b > a {
                ui.draw.rect(rect(a, r.b() - 1.0, b - a, 1.0), if c.done { t.info } else { t.warn });
            }
        }
        if let Some(h) = self.head.filter(|_| ppf >= 8.0) {
            ui.draw.rect(rect(x(h as f64), r.b() - 3.0, ppf as f32, 3.0), t.lift(0.10));
        }
        // The axis itself.
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        out.seek = axis_drag(ui, &o, r, &v, self.targets, self.base, self.len);
        if o.right_clicked {
            out.menu = Some(v.to_world(r, ui.input.mouse).0);
        }
        if ui.over_free(r) {
            out.hover = Some(v.to_world(r, ui.input.mouse).0);
        }
        self.ears(ui, r, &mut out);
        ui.draw.pop_clip();
        let label = tr("ui.ruler");
        let val = self.head.map(|h| self.base.timecode(h)).unwrap_or_default();
        ui.pop_scope();
        ui.node(id, self.key, r, Role::Ruler, label.text, |n| {
            n.value(val);
        });
        out
    }
    fn ticks(&self, ui: &mut Ui, r: Rect, dark: (Option<i64>, Option<i64>)) {
        let t = ui.theme;
        let v = self.view;
        let ppf = v.zx;
        let s = ruler_steps(self.base.rate, ppf);
        let hair = ui.draw.hair();
        let first = ((v.x - 1.0).floor() as i64 + self.base.start).div_euclid(s.major) * s.major;
        let last = (v.x + r.w as f64 / ppf).ceil() as i64 + self.base.start;
        let label_every = {
            // Labels never overlap.
            let w = ui.draw.text.width(&self.base.timecode(0), N10) + 12.0;
            ((w as f64 / (s.major as f64 * ppf)).ceil() as i64).max(1)
        };
        let mut f = first;
        while f <= last {
            let fx = v.sx(r, (f - self.base.start) as f64);
            let mut k = s.minor;
            while k < s.major {
                let tx = v.sx(r, (f + k - self.base.start) as f64);
                if tx >= r.x && tx <= r.r() {
                    let medium = s.major % 2 == 0 && k * 2 == s.major;
                    let h = if medium { 8.0 } else { 5.0 };
                    let sx = ui.draw.snap(tx);
                    ui.draw.rect(rect(sx, r.b() - h, hair, h), t.line_firm);
                    if ppf >= 40.0 {
                        let n = (f + k).rem_euclid(self.base.rate.nominal()).to_string();
                        if self.clear(ui, sx, r, &n) {
                            ui.draw.text(sx + 4.0, ui.draw.snap(r.y + 10.0), &n, N10, t.text_4);
                        }
                    }
                }
                k += s.minor;
            }
            let sx = ui.draw.snap(fx);
            ui.draw.rect(rect(sx, r.b() - 14.0, hair, 14.0), t.line_strong);
            // a label that is cut at the left edge says nothing
            if (f / s.major).rem_euclid(label_every) == 0 && sx + 3.0 >= r.x {
                let at = f - self.base.start;
                let out = dark.0.is_some_and(|a| at < a) || dark.1.is_some_and(|b| at >= b);
                let s = self.base.rate.timecode(f, self.base.drop).replace('-', "−");
                if self.clear(ui, sx, r, &s) {
                    ui.draw.text(sx + 4.0, ui.draw.snap(r.y + 10.0), &s, N10, if out { t.text_4 } else { t.text_3 });
                }
            }
            f += s.major;
        }
    }
    /// No sign stands on a label (with 2 points round it).
    fn clear(&self, ui: &mut Ui, sx: f32, r: Rect, text: &str) -> bool {
        if self.signs.is_empty() {
            return true;
        }
        let label = rect(sx + 2.0, r.y + 1.0, ui.draw.text.width(text, N10) + 4.0, 11.0);
        !self.signs.iter().any(|s| s.overlaps(&label))
    }
    /// In and out ears and the band between them.
    fn ears(&self, ui: &mut Ui, r: Rect, out: &mut RulerOut) {
        let Some((a, b)) = self.marks else { return };
        let t = ui.theme;
        let v = self.view;
        let (xa, xb) = (v.sx(r, a as f64), v.sx(r, b as f64));
        let sid = ui.id_of("marks");
        let mut st = *ui.state::<DragState>(sid);
        let band = rect(xa, r.b() - 4.0, (xb - xa).max(0.0), 4.0);
        let parts = [
            ("band", rect(band.x, r.b() - 6.0, band.w, 6.0), 3u8),
            ("in", rect(xa - 2.0, r.y + 13.0, 12.0, 14.0), 1),
            ("out", rect(xb - 10.0, r.y + 13.0, 12.0, 14.0), 2),
        ];
        let names = [tr("ui.in_to_out"), tr("ui.in"), tr("ui.out")];
        let mut live = 0;
        for ((key, pr, which), name) in parts.into_iter().zip(names) {
            let id = ui.id_of(key);
            let o = ui.interact(pr, id, Sense::CLICK | Sense::DRAG).cursor(ui, Cursor::ResizeH);
            if o.drag_started && o.button == MouseButton::Left {
                st = DragState { live: true, which, acc: 0.0, start: (a, b), began: false };
            }
            if st.live && st.which == which {
                live = which;
                let cancel = ui.input.take(Mods::NONE, Key::Escape);
                if cancel || !o.held {
                    st.live = false;
                    if st.began {
                        let m = if cancel { st.start } else { (a, b) };
                        out.marks = Some((m.0, m.1, if cancel { EditPhase::Cancel } else { EditPhase::End }));
                    }
                    if cancel {
                        ui.release();
                    }
                } else if !o.drag_started {
                    let k = if grammar::careful(ui.input.mods) { grammar::FINE as f64 } else { 1.0 };
                    st.acc += o.delta.x as f64 * k / v.zx;
                    let land = |f: f64| {
                        if grammar::stepped(ui.input.mods) {
                            nearest(self.targets, f).unwrap_or(f.round() as i64)
                        } else {
                            f.round() as i64
                        }
                    };
                    let (s0, s1) = st.start;
                    let m = match which {
                        1 => (land(s0 as f64 + st.acc).min(s1 - 1), s1),
                        2 => (s0, land(s1 as f64 + st.acc).max(s0 + 1)),
                        _ => {
                            let n = land(s0 as f64 + st.acc);
                            (n, n + s1 - s0)
                        }
                    };
                    if m != (a, b) {
                        out.marks = Some((m.0, m.1, if st.began { EditPhase::Change } else { EditPhase::Begin }));
                        st.began = true;
                    }
                    let f = if which == 2 { b } else { a };
                    let tc = self.base.timecode(f);
                    ui.drag_plate(&tc, false);
                }
            }
            let val = self.base.timecode(if which == 2 { b - 1 } else { a });
            ui.node(id, key, pr, Role::Key, name.text, |n| {
                n.value(val);
                n.min_hit = 6.0;
            });
        }
        *ui.state::<DragState>(sid) = st;
        let c = if live != 0 { t.accent } else { t.text_1 };
        ui.draw.rect(rect(band.x, r.b() - 3.0, band.w, 3.0), if live != 0 { t.accent } else { t.text_3 });
        let hair = ui.draw.hair();
        let (y0, y1) = (r.y + 15.0, r.y + 25.0);
        ui.draw.poly(&[vec2(xa, y0), vec2(xa, y1), vec2(xa + 8.0, y1)], c, Some((hair, t.bg_app)));
        ui.draw.poly(&[vec2(xb, y0), vec2(xb, y1), vec2(xb - 8.0, y1)], c, Some((hair, t.bg_app)));
    }
}
fn nearest(t: &[i64], f: f64) -> Option<i64> {
    t.iter().copied().min_by(|a, b| (*a as f64 - f).abs().total_cmp(&(*b as f64 - f).abs()))
}
/// Press places, drag scrubs (GT-8): ⇧ a tenth, ⌘ lands on targets (whole seconds when there are none). Esc: `Cancel`, the playhead goes back to where it was before the press.
pub fn axis_drag(ui: &mut Ui, o: &Response, r: Rect, v: &View, targets: &[i64], base: TimeBase, len: Option<i64>) -> Option<Seek> {
    let id = o.id.child("axis");
    let mut st = *ui.state::<DragState>(id);
    let m = ui.input.mods;
    let clamp = |f: f64| len.map_or(f, |n| f.clamp(0.0, (n - 1).max(0) as f64)).max(0.0);
    if o.pressed {
        let f = clamp(v.to_world(r, ui.input.mouse).0.floor());
        st = DragState { live: true, which: 0, acc: v.to_world(r, ui.input.mouse).0, start: (0, 0), began: true };
        *ui.state::<DragState>(id) = st;
        return Some(Seek { frame: f, phase: EditPhase::Begin });
    }
    if !st.live {
        return None;
    }
    let cancel = o.held && ui.input.take(Mods::NONE, Key::Escape);
    if cancel {
        ui.release()
    }
    if cancel || !o.held {
        st.live = false;
        *ui.state::<DragState>(id) = st;
        // (taken back: whoever places the playhead puts it back where it was)
        return Some(Seek { frame: clamp(st.acc.floor()), phase: if cancel || o.cancelled { EditPhase::Cancel } else { EditPhase::End } });
    }
    let d = ui.input.delta.x as f64 / v.zx;
    if d == 0.0 {
        return None;
    }
    st.acc += d * if grammar::careful(m) { grammar::FINE as f64 } else { 1.0 };
    *ui.state::<DragState>(id) = st;
    let f = if grammar::stepped(m) {
        let fps = base.rate.nominal();
        nearest(targets, st.acc).unwrap_or((st.acc / fps as f64).round() as i64 * fps) as f64
    } else {
        st.acc.floor()
    };
    Some(Seek { frame: clamp(f), phase: EditPhase::Change })
}

/// Pupil of the playhead.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum HeadState {
    #[default]
    Parked,
    Rolling,
    Dragged,
    /// Axis the transport is not driving.
    Idle,
}
/// Marker on a ruler or clip.
#[derive(Copy, Clone, Debug)]
pub struct MarkerLook {
    pub color: Color,
    pub selected: bool,
    pub note: bool,
    /// Disabled with `D`: outline only.
    pub off: bool,
}
impl Ui {
    /// Playhead over a ruler and the area below it; `x` is the left edge of the current frame.
    pub fn playhead(&mut self, key: &str, ruler: Rect, body: Rect, x: f32, state: HeadState) {
        let t = self.theme;
        let id = self.id_of(key);
        let x = self.draw.snap(x);
        if x < ruler.x - 8.0 || x > ruler.r() + 8.0 {
            return;
        }
        let c = if state == HeadState::Idle { t.accent_dim } else { t.accent };
        let hair = self.draw.hair();
        let (w, h) = match state {
            HeadState::Parked => (4.5, 10.0),
            HeadState::Rolling => (1.5, 10.0),
            HeadState::Dragged => (7.0, 10.0),
            HeadState::Idle => (3.5, 8.0),
        };
        let w = self.animate(id.child("pupil"), w, M_PUPIL);
        let radius = if state == HeadState::Idle { 5.0 } else { 6.0 };
        self.overlay(|ui| {
            ui.draw.push_clip(body);
            ui.draw.rect(rect(x - hair, body.y, hair, body.h), t.casing);
            ui.draw.rect(rect(x + 1.0, body.y, hair, body.h), t.casing);
            ui.draw.rect(rect(x, body.y, 1.0, body.h), c);
            ui.draw.pop_clip();
            // whole at the first frame of the view, over what stands at the left
            ui.draw.push_clip(if x >= ruler.x - 0.5 { rect(ruler.x - 7.0, ruler.y, ruler.w + 7.0, ruler.h) } else { ruler });
            let p = vec2(x + 0.5, ruler.y + 19.0);
            ui.draw.rect(rect(x, p.y, 1.0, ruler.b() - p.y), c);
            ui.draw.circle(p, radius + hair, t.bg_app);
            ui.draw.circle(p, radius, c);
            ui.draw.slit(p, w, h, t.bg_app, None);
            ui.draw.pop_clip();
        });
    }
    /// Skimmer line with its time plate in the ruler.
    pub fn skimmer(&mut self, ruler: Rect, body: Rect, x: f32, text: &str) {
        let t = self.theme;
        let x = self.draw.snap(x);
        let hair = self.draw.hair();
        self.overlay(|ui| {
            ui.draw.push_clip(rect(body.x, ruler.y, body.w, body.b() - ruler.y));
            ui.draw.rect(rect(x, ruler.y + 12.0, hair, body.b() - ruler.y - 12.0), t.text_2);
            let w = (ui.draw.text.width(text, N10) + 8.0).ceil();
            let p = rect((x - w * 0.5).clamp(body.x, (body.r() - w).max(body.x)), ruler.y, w, 12.0);
            ui.draw.rrect(p, R2, t.plate_drag);
            ui.draw.text_in(p, text, N10, t.text_1, Align::Center);
            ui.draw.pop_clip();
        });
    }
    /// House of a timeline marker (10 × 13, pointing down at `x`); `top` is the top of the house.
    pub fn marker(&mut self, x: f32, top: f32, k: &MarkerLook) {
        self.marker_sized(x, top, 13.0, k);
    }
    /// The same, `h` high.
    pub fn marker_sized(&mut self, x: f32, top: f32, h: f32, k: &MarkerLook) {
        let t = self.theme;
        let z = h / 13.0;
        let pts: Vec<Vec2> =
            [(-5.0, 0.0), (5.0, 0.0), (5.0, 8.0), (0.0, 13.0), (-5.0, 8.0)].iter().map(|p| vec2(x + p.0 * z, top + p.1 * z)).collect();
        let hair = self.draw.hair();
        if k.off {
            self.draw.poly(&pts, t.bg_lane, Some((1.0, k.color)));
        } else {
            self.draw.poly(&pts, k.color, Some((hair, t.bg_app)));
        }
        if k.selected {
            self.draw.poly(&pts, Color::CLEAR, Some((1.5, t.sel_edge)));
        }
        if k.note {
            self.draw.circle(vec2(x, top + 5.0 * z), 1.5, if k.off { k.color } else { t.text_inv });
        }
    }
    /// Hit area of a ruler marker.
    pub fn marker_hit(x: f32, top: f32) -> Rect {
        rect(x - 6.0, top - 1.5, 12.0, 16.0)
    }
}

/// Row of the overview strip.
#[derive(Clone, Debug)]
pub struct OverviewRow {
    /// (first frame, end frame, color)
    pub blocks: Vec<(i64, i64, Color)>,
}
#[derive(Copy, Clone, Debug, Default)]
pub struct OverviewOut {
    pub seek: Option<Seek>,
    /// New scroll position and points per frame of the main view.
    pub view: Option<(f64, f64)>,
}
/// Whole timeline in a strip (6.9): an axis; the visible range is a handle.
pub struct Overview<'a> {
    pub base: TimeBase,
    pub len: i64,
    pub rows: &'a [OverviewRow],
    pub markers: &'a [(i64, Color)],
    pub marks: Option<(i64, i64)>,
    pub head: i64,
    /// View of the main timeline and the width of its area in points.
    pub view: View,
    pub width: f32,
}
impl Overview<'_> {
    pub fn show(&self, ui: &mut Ui, key: &str, r: Rect) -> OverviewOut {
        let t = ui.theme;
        let r = ui.draw.snap_rect(r);
        let mut out = OverviewOut::default();
        let id = ui.make_id(key);
        ui.push_scope_id(id, key);
        ui.draw.push_clip(r);
        ui.draw.rect(r, t.bg_well);
        let len = self.len.max(1) as f64;
        let k = r.w as f64 / len;
        let x = |f: f64| r.x + (f * k) as f32;
        let n = self.rows.len().clamp(1, 6);
        let h = ((r.h - 8.0) / n as f32).clamp(1.0, 3.0);
        for (i, row) in self.rows.iter().take(6).enumerate() {
            let y = r.y + 5.0 + i as f32 * (h + 0.5);
            for (a, b, c) in &row.blocks {
                let (xa, xb) = (x(*a as f64), x(*b as f64));
                ui.draw.rect(rect(xa, y, (xb - xa).max(ui.draw.hair()), h), *c);
            }
        }
        for (f, c) in self.markers {
            ui.draw.rect(rect(x(*f as f64), r.y, 1.0, 5.0), *c);
        }
        if let Some((a, b)) = self.marks {
            ui.draw.rect(rect(x(a as f64), r.b() - 1.0, x(b as f64) - x(a as f64), 1.0), t.text_3);
        }
        // Axis below, visible-range handle above.
        let o = ui.interact(r, id, Sense::CLICK | Sense::DRAG);
        let v = View { x: 0.0, y: 0.0, zx: k, zy: 1.0 };
        out.seek = axis_drag(ui, &o, r, &v, &[], self.base, Some(self.len));
        let vis = self.width as f64 / self.view.zx;
        let (va, vb) = (x(self.view.x), x(self.view.x + vis));
        let win = rect(va.max(r.x), r.y, (vb.min(r.r()) - va.max(r.x)).max(6.0), r.h);
        let wid = ui.id_of("range");
        // a range that covers everything cannot be moved: the axis below it gets the presses
        let all = va <= r.x && vb >= r.r();
        let wo = ui.interact(if all { rect(r.x, r.y, 0.0, 0.0) } else { win }, wid, Sense::CLICK | Sense::DRAG);
        let wo = if all { wo } else { wo.cursor(ui, Cursor::Grab) };
        if wo.clicked {
            out.seek = Some(Seek { frame: v.to_world(r, ui.input.mouse).0.clamp(0.0, len), phase: EditPhase::Once });
        }
        let mut view = None;
        let mut moved = |ui: &mut Ui, a: f64, b: f64| {
            let span = (b - a).clamp(8.0, len * 1.2);
            let a = a.clamp(-len * 0.1, (len * 1.1 - span).max(0.0));
            view = Some((a, self.width as f64 / span));
            ui.relayout();
        };
        // (Esc in the middle: what was seen before is seen again, wherever that was)
        let mut before = None;
        // from where the hand took it, with all that it has gone since (G-19)
        let held = |ui: &mut Ui, id: Id, began: bool| {
            let from: &mut (f64, f64) = ui.state(id);
            if began {
                *from = (self.view.x, self.view.x + vis);
            }
            *from
        };
        if ui.taken_back(&wo) {
            before = wo.dragging.then(|| held(ui, wid, false))
        } else if wo.dragging {
            let (a, b) = held(ui, wid, wo.drag_started);
            let d = wo.total.x as f64 / k;
            moved(ui, a + d, b + d);
            ui.cursor(Cursor::Grabbing);
        }
        for (left, key) in [(true, "start"), (false, "end")] {
            let hx = if left { win.x } else { win.r() - 5.0 };
            let hr = rect(hx, r.y, 5.0, r.h);
            let hid = ui.id_of(key);
            let ho = ui.interact(hr.inset2(-3.0, 0.0), hid, Sense::CLICK | Sense::DRAG).at_edge(ui).cursor(ui, Cursor::ResizeH);
            if ho.double_clicked {
                moved(ui, 0.0, len)
            }
            if ui.taken_back(&ho) {
                before = ho.dragging.then(|| held(ui, hid, false))
            } else if ho.dragging {
                let d = ho.total.x as f64 / k;
                // the hand has the end that is seen: what lies outside of the strip is not eaten first
                let (a, b) = held(ui, hid, ho.drag_started);
                let (a, b) = (if left && d > 0.0 { a.max(0.0) } else { a }, if left { b.min(len * 1.1) } else if d < 0.0 { b.min(len) } else { b });
                if left { moved(ui, (a + d).min(b - 8.0), b) } else { moved(ui, a, (b + d).max(a + 8.0)) }
            }
            let pulled = ui.edge(hid, hr) as f64 / k;
            if pulled != 0.0 {
                // (from the end that is seen)
                let (a, b) = (self.view.x, self.view.x + vis);
                if left { moved(ui, (a.max(0.0) + pulled).min(b - 8.0), b.min(len * 1.1)) } else { moved(ui, a, (b.min(len) + pulled).max(a + 8.0)) }
            }
            ui.node(hid, key, hr, Role::Splitter, tr("ui.visible_range").text, |n| {
                n.value(tr(if left { "ui.at_start" } else { "ui.at_end" }).text);
                n.hit(hr.inset2(-3.0, 0.0));
                n.min_hit = 11.0;
            });
        }
        out.view = before.map(|(a, b)| (a, self.width as f64 / (b - a))).or(view);
        if !all {
            let hair = ui.draw.hair();
            ui.draw.boxed(win, &crate::render::BoxStyle::new(t.lift(0.06)).border(hair, t.line_strong));
        }
        for hx in [win.x, win.r() - 5.0] {
            ui.draw.rect(rect(hx, r.y, 5.0, r.h), t.text_3);
            ui.draw.slit(vec2(hx + 2.5, r.cy()), 2.0, 10.0, t.bg_well, None);
        }
        ui.draw.rect(rect(x(self.head as f64), r.y, 1.0, r.h), t.accent);
        ui.draw.pop_clip();
        ui.pop_scope();
        ui.node(id, key, r, Role::Ruler, tr("ui.overview").text, |n| {
            n.value(self.base.timecode(self.head));
            n.min_hit = 18.0;
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn steps_follow_the_spec() {
        let r = FrameRate::new(24, 1);
        // Far out: minutes; close in: single frames.
        assert_eq!(ruler_steps(r, 0.1).major, 60 * 24);
        assert_eq!(ruler_steps(r, 64.0), RulerSteps { major: 2, minor: 1 });
        assert_eq!(ruler_steps(r, 100.0), RulerSteps { major: 1, minor: 1 });
        for ppf in [0.001, 0.01, 0.05, 0.3, 1.0, 3.0, 9.0, 11.0, 13.0, 50.0] {
            let s = ruler_steps(r, ppf);
            assert!(s.major as f64 * ppf >= 96.0, "{ppf}");
            assert_eq!(s.major % s.minor, 0);
            assert!(s.minor == s.major || s.minor as f64 * ppf >= 7.0, "{ppf} {s:?}");
        }
    }
}
