//! On-screen controls (GT-9, G-63 to G-68): one set of handles for transform, crop, windows, titles, corner pin, track points and wipe.
//! Geometry is in picture pixels; `PictureMap` says where the frame is drawn. ⇧ careful, ⌘ stepped, ⌥ copy, Esc restores; a double click on
//! a handle types its numbers.
mod boxes;
mod path;
mod shapes;
mod soft;

pub use boxes::*;
pub use path::*;
pub use shapes::*;
pub use soft::*;

use super::*;
use crate::color::Color;
use crate::core::grammar::{self, Travel};
use crate::core::{Cursor, EditPhase, Key, Mods, MouseButton, PopupOpts, Sense, Side};
use crate::i18n::tr;
use crate::render::BoxStyle;
use pn_base::{Rect, Vec2, rect, vec2};
use std::cell::Cell;
use std::rc::Rc;

/// Where the full frame is drawn on screen, and its size in pixels.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PictureMap {
    pub rect: Rect,
    pub size: Vec2,
    /// What the control lies on is tilted, or the whole picture is seen elsewhere.
    pub warp: Option<Warp>,
    /// Of that: how the whole picture is seen.
    pub view: Option<Warp>,
}
/// A plane that is seen tilted: homographies of picture pixels, row by row, there and back.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Warp {
    to: [f64; 9],
    back: [f64; 9],
}
impl Warp {
    /// None: it has no way back.
    pub fn new(to: [f64; 9]) -> Option<Warp> {
        let m = &to;
        let c = |a: usize, b: usize, c: usize, d: usize| m[a] * m[d] - m[b] * m[c];
        let det = m[0] * c(4, 5, 7, 8) - m[1] * c(3, 5, 6, 8) + m[2] * c(3, 4, 6, 7);
        let back = [c(4, 5, 7, 8), -c(1, 2, 7, 8), c(1, 2, 4, 5), -c(3, 5, 6, 8), c(0, 2, 6, 8), -c(0, 2, 3, 5), c(3, 4, 6, 7), -c(0, 1, 6, 7), c(0, 1, 3, 4)].map(|x| x / det);
        back.iter().chain(&to).all(|x| x.is_finite()).then_some(Warp { to, back })
    }
    /// This one, then the other.
    pub fn then(&self, o: &Warp) -> Warp {
        let mul = |a: &[f64; 9], b: &[f64; 9]| std::array::from_fn(|i| (0..3).map(|k| a[i / 3 * 3 + k] * b[k * 3 + i % 3]).sum());
        Warp { to: mul(&o.to, &self.to), back: mul(&self.back, &o.back) }
    }
    fn at(m: &[f64; 9], p: Vec2) -> Vec2 {
        let (x, y) = (p.x as f64, p.y as f64);
        // (past the horizon there is nothing to hold: far away, on the side it came from)
        let w = (m[6] * x + m[7] * y + m[8]).max(1e-3);
        vec2(((m[0] * x + m[1] * y + m[2]) / w) as f32, ((m[3] * x + m[4] * y + m[5]) / w) as f32)
    }
}
impl PictureMap {
    pub fn new(rect: Rect, size: Vec2) -> PictureMap {
        PictureMap { rect, size, warp: None, view: None }
    }
    pub fn scale(&self) -> Vec2 {
        vec2(self.rect.w / self.size.x.max(1.0), self.rect.h / self.size.y.max(1.0))
    }
    pub fn to_screen(&self, p: Vec2) -> Vec2 {
        let p = self.warp.map_or(p, |w| Warp::at(&w.to, p));
        let s = self.scale();
        vec2(self.rect.x + p.x * s.x, self.rect.y + p.y * s.y)
    }
    pub fn to_picture(&self, p: Vec2) -> Vec2 {
        let s = self.scale();
        let p = vec2((p.x - self.rect.x) / s.x, (p.y - self.rect.y) / s.y);
        self.warp.map_or(p, |w| Warp::at(&w.back, p))
    }
    /// Screen travel → picture travel.
    pub fn travel(&self, d: Vec2) -> Vec2 {
        let s = self.scale();
        vec2(d.x / s.x, d.y / s.y)
    }
    /// The same for what is moved as a whole, from a place on the screen: in the picture, however tilted what lies in it.
    pub fn travel_whole(&self, at: Vec2, d: Vec2) -> Vec2 {
        let m = PictureMap { warp: self.view, ..*self };
        m.travel_from(at, d)
    }
    /// The same from a place on the screen: on what is tilted it depends on where.
    pub fn travel_from(&self, at: Vec2, d: Vec2) -> Vec2 {
        if self.warp.is_none() { self.travel(d) } else { self.to_picture(at + d) - self.to_picture(at) }
    }
}
/// Lines positions snap to and ⌘ lands on (picture pixels).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OscTargets {
    pub xs: Vec<f32>,
    pub ys: Vec<f32>,
}
impl OscTargets {
    /// Edges, centre, thirds and safe areas of the frame.
    pub fn frame(size: Vec2) -> Self {
        let f = |l: f32| [0.0, 0.035, 0.05, 1.0 / 3.0, 0.5, 2.0 / 3.0, 0.95, 0.965, 1.0].map(|k| l * k).to_vec();
        OscTargets { xs: f(size.x), ys: f(size.y) }
    }
    /// Add edges and centre of another object.
    pub fn object(mut self, r: Rect) -> Self {
        self.xs.extend([r.x, r.cx(), r.r()]);
        self.ys.extend([r.y, r.cy(), r.b()]);
        self
    }
}
/// Handle that is being dragged.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum OscPart {
    Body,
    /// 0 top left, then clockwise.
    Corner(u8),
    /// 0 top, 1 right, 2 bottom, 3 left.
    Edge(u8),
    Rotate,
    Anchor,
    Softness(u8),
    /// The roundness of the corners of a box.
    Radius,
    /// The outline of an ellipse: both axes.
    Rim,
    Point(u16),
    /// The line from a point to the next one.
    Segment(u16),
    /// (point, 0 = in, 1 = out)
    Arm(u16, u8),
}
/// Change made with a handle. `phase` as for parameters; `Cancel` carries the geometry before the drag.
#[derive(Clone, Debug, PartialEq)]
pub struct OscEdit<T> {
    pub value: T,
    pub part: OscPart,
    pub phase: EditPhase,
    /// ⌥: leave the original, this is a copy.
    pub copy: bool,
}
/// Result of one pass of an on-screen control.
#[derive(Clone, Debug)]
pub struct OscOut<T> {
    pub edit: Option<OscEdit<T>>,
    /// Plain click on the body: make it the subject.
    pub clicked: bool,
    /// Double click on the body: open it.
    pub open: bool,
    /// Right press on the body.
    pub menu: bool,
    pub hovered: bool,
    /// The pointer is over or holds one of its handles.
    pub busy: bool,
    /// Double click on a handle whose numbers the application shows itself (`OscLook::numbers`).
    pub typed: Option<OscPart>,
    /// Handle that is being dragged, the plate of which is the application's.
    pub dragged: Option<OscPart>,
}
impl<T> Default for OscOut<T> {
    fn default() -> Self {
        OscOut { edit: None, clicked: false, open: false, menu: false, hovered: false, busy: false, typed: None, dragged: None }
    }
}
/// State of the object the handles belong to, and the words on the plate.
#[derive(Copy, Clone, Debug)]
pub struct OscLook<'a> {
    pub name: &'a str,
    pub addr: &'a str,
    /// Handles are shown; otherwise a thin clickable outline.
    pub subject: bool,
    /// Disabled with `D`.
    pub off: bool,
    /// Why it cannot be moved.
    pub locked: Option<&'a str>,
    /// Snapping is on.
    pub snap: bool,
    /// The plate of a drag and a double click on a handle show the geometry in picture pixels. Otherwise the application shows the parameters
    /// behind the handle (`OscOut::dragged`, `OscOut::typed`).
    pub numbers: bool,
}
impl Ui {
    /// A line over the picture, seen on black and on white: with a casing of 1 pt on both sides.
    pub fn cased_line(&mut self, pts: &[Vec2], closed: bool, w: f32, c: Color, dash: Option<(f32, f32, f32)>) {
        let casing = self.theme.osc_casing;
        let (pts, w) = on_pixels(self, pts, closed, w);
        self.draw.polyline(&pts, w + 2.0 * self.draw.grid_width(1.0), casing, closed);
        self.draw.polyline_ex(&pts, w, &|_| c, closed, dash);
    }
}
/// What runs along the pixels lies on them (section 3, rule 1): its points, and its width in whole device pixels. Anything else as it is.
fn on_pixels<'a>(ui: &Ui, pts: &'a [Vec2], closed: bool, w: f32) -> (std::borrow::Cow<'a, [Vec2]>, f32) {
    let n = pts.len();
    let along = |i: usize| {
        let d = pts[(i + 1) % n] - pts[i];
        d.x.abs() < 0.02 || d.y.abs() < 0.02
    };
    if n < 2 || !(0..if closed { n } else { n - 1 }).all(along) {
        return (pts.into(), w);
    }
    let w = ui.draw.grid_width(w);
    (pts.iter().map(|p| ui.draw.on_grid(*p, w)).collect::<Vec<_>>().into(), w)
}
impl<'a> OscLook<'a> {
    pub fn new(name: &'a str, addr: &'a str) -> Self {
        OscLook { name, addr, subject: true, off: false, locked: None, snap: true, numbers: true }
    }
}
/// Shared setup of the controls in one viewer: where they may be drawn and what they snap to.
#[derive(Clone)]
pub struct Gizmos {
    pub map: PictureMap,
    /// Viewer area including the surround.
    pub area: Rect,
    pub targets: OscTargets,
    /// The pointer is on the line of one that is not the subject, drawn before it: the inside of the subject leaves the press to that line.
    sibling: Rc<Cell<bool>>,
}
impl Gizmos {
    pub fn new(map: PictureMap, area: Rect) -> Self {
        Gizmos { map, area, targets: OscTargets::frame(map.size), sibling: Rc::default() }
    }
    pub fn targets(mut self, t: OscTargets) -> Self {
        self.targets = t;
        self
    }
    /// On a plane that is seen tilted; nothing of the frame is parallel to it, so nothing snaps.
    pub fn warped(mut self, w: Warp) -> Self {
        // (what it lies on may be tilted or moved as a whole)
        self.map.warp = Some(self.map.warp.map_or(w, |f| w.then(&f)));
        self.targets(OscTargets::default())
    }
    /// Line with casing.
    pub fn line(&self, ui: &mut Ui, pts: &[Vec2], closed: bool, look: &OscLook, hovered: bool) {
        let t = ui.theme;
        if !look.subject {
            let c = if hovered { t.osc_line } else { t.osc_guide };
            let (pts, w) = on_pixels(ui, pts, closed, 1.0);
            ui.draw.polyline(&pts, w, c, closed);
            return;
        }
        ui.cased_line(pts, closed, 1.5, t.osc_line, look.off.then_some((2.0, 6.0, 0.0)));
    }
    /// The lines of one shape, which are pulled where they are: of several in reach the one nearest to the pointer. The cursor, the hint and a
    /// stronger line say which it is. Call it after the lines are drawn and before the handles, which lie over them. (The line of the body is
    /// here for its distance only.)
    fn pulled(&self, ui: &mut Ui, id: Id, lines: &[PullLine]) -> Vec<(OscPart, Response)> {
        let m = ui.input.mouse;
        let near = nearest(lines, m);
        let mut out = vec![];
        for (i, l) in lines.iter().enumerate().filter(|x| x.1.part != OscPart::Body) {
            let lid = id.child(("line", l.part.key()));
            let hit = if near == Some(i) || ui.active() == lid { rect(m.x - 6.0, m.y - 6.0, 12.0, 12.0) } else { rect(0.0, 0.0, 0.0, 0.0) };
            let r = ui.interact(hit, lid, Sense::CLICK | Sense::DRAG);
            if r.hovered || r.held {
                if let Some((_, p, k)) = l.near(m) {
                    ui.cursor(across(p[k], p[(k + 1) % p.len()]));
                    let dash = matches!(l.part, OscPart::Softness(_) | OscPart::Radius).then_some((4.0, 3.0, 0.0));
                    let c = if r.held { ui.theme.accent } else { ui.theme.osc_line };
                    for p in l.pieces() {
                        ui.draw.polyline_ex(p, 2.5, &|_| c, l.closed, dash);
                    }
                }
                ui.set_hint(l.name);
            }
            out.push((l.part, r));
        }
        out
    }
    /// Softness outline: dashed.
    pub fn soft(&self, ui: &mut Ui, pts: &[Vec2], closed: bool) {
        let t = ui.theme;
        ui.draw.polyline(pts, 2.5, t.osc_casing.fade(0.5), closed);
        ui.draw.polyline_ex(pts, 1.0, &|_| t.osc_line, closed, Some((4.0, 3.0, 0.0)));
    }
    /// One handle. Returns its response; the caller decides what a drag does.
    #[allow(clippy::too_many_arguments)]
    pub fn handle(&self, ui: &mut Ui, id: Id, key: &str, name: &str, kind: HandleKind, p: Vec2, angle: f32, live: bool) -> Response {
        let t = ui.theme;
        // a handle at the edge stays whole (one that is far away is not brought here)
        let room = self.area.inset(6.0);
        let near = vec2(p.x.clamp(room.x, room.r().max(room.x)), p.y.clamp(room.y, room.b().max(room.y)));
        let p = if (near - p).len() <= 14.0 { near } else { p };
        let hit = match kind {
            HandleKind::Cross => 18.0,
            HandleKind::Slit => 32.0,
            _ => 16.0,
        };
        let hr = if kind == HandleKind::Slit {
            rect(p.x - 10.0, p.y - 16.0, 20.0, 32.0)
        } else {
            rect(p.x - hit * 0.5, p.y - hit * 0.5, hit, hit)
        };
        let o = ui.interact(hr, id, Sense::CLICK | Sense::DRAG);
        let o = o.cursor(ui, kind.cursor(angle));
        let grow = if o.hovered || live { 2.0 } else { 0.0 };
        let c = if live { t.accent } else { t.osc_line };
        let d = kind.size() + grow;
        let turn = |q: Vec2| {
            let (s, cs) = angle.to_radians().sin_cos();
            vec2(p.x + q.x * cs - q.y * s, p.y + q.x * s + q.y * cs)
        };
        let quad = |w: f32, h: f32| [turn(vec2(-w, -h)), turn(vec2(w, -h)), turn(vec2(w, h)), turn(vec2(-w, h))];
        match kind {
            HandleKind::Corner | HandleKind::Point { .. } => {
                let sel = matches!(kind, HandleKind::Point { selected: true });
                let q = quad(d * 0.5, d * 0.5);
                ui.draw.poly(&q, if sel { t.accent } else { c }, Some((1.0, t.osc_casing.alpha(1.0))));
            }
            HandleKind::Side { vertical } => {
                let (w, h) = if vertical { (2.0 + grow * 0.25, d * 0.5) } else { (d * 0.5, 2.0 + grow * 0.25) };
                ui.draw.poly(&quad(w, h), c, Some((1.0, t.osc_casing.alpha(1.0))));
            }
            HandleKind::Disc | HandleKind::Arm => {
                ui.draw.circle(p, d * 0.5 + 1.0, t.osc_casing);
                ui.draw.circle(p, d * 0.5, c);
            }
            HandleKind::Diamond => {
                let h = d * 0.5 + 1.0;
                ui.draw.poly(
                    &[vec2(p.x, p.y - h), vec2(p.x + h, p.y), vec2(p.x, p.y + h), vec2(p.x - h, p.y)],
                    c,
                    Some((1.0, t.osc_casing.alpha(1.0))),
                );
            }
            HandleKind::Cross => {
                let h = d * 0.5;
                let p = ui.draw.on_grid(p, 1.0);
                for (a, b) in [(vec2(p.x - h, p.y), vec2(p.x + h, p.y)), (vec2(p.x, p.y - h), vec2(p.x, p.y + h))] {
                    ui.draw.line_butt(a, b, 3.0, t.osc_casing);
                }
                for (a, b) in [(vec2(p.x - h, p.y), vec2(p.x + h, p.y)), (vec2(p.x, p.y - h), vec2(p.x, p.y + h))] {
                    ui.draw.line_butt(a, b, 1.0, c);
                }
                ui.draw.ring(p, 4.0, 3.0, t.osc_casing);
                ui.draw.ring(p, 4.0, 1.0, c);
            }
            HandleKind::Slit => ui.draw.slit(p, 5.0 + grow * 0.5, 28.0, c, Some((1.0, t.osc_casing.alpha(1.0)))),
        }
        ui.node(id, key, hr, Role::Key, name, |n| {
            n.min_hit = 14.0;
        });
        if o.hovered {
            ui.set_hint(name);
        }
        o
    }
    /// Snap a position: `cands` are the x (y) values of the object that may land on a target. Returns the correction.
    fn land(&self, cands: &[f32], targets: &[f32], reach: f32) -> Option<(f32, f32)> {
        let mut best: Option<(f32, f32)> = None;
        for c in cands {
            for t in targets {
                let d = t - c;
                if d.abs() <= reach && best.is_none_or(|b| d.abs() < b.0.abs()) {
                    best = Some((d, *t));
                }
            }
        }
        best
    }
    /// Correct a moved object: ⌘ lands on targets, otherwise it snaps within 8 pt (leaving takes 12). Draws the guide it snapped to.
    pub fn settle(&self, ui: &mut Ui, id: Id, xs: &[f32], ys: &[f32], look: &OscLook) -> Vec2 {
        let m = ui.input.mods;
        let s = self.map.scale();
        let sid = id.child("snapped");
        let was = *ui.state::<(bool, bool)>(sid);
        if grammar::careful(m) || !(look.snap || grammar::stepped(m)) {
            *ui.state::<(bool, bool)>(sid) = (false, false);
            return vec2(0.0, 0.0);
        }
        let reach =
            |was: bool, s: f32| if grammar::stepped(m) { f32::MAX } else { (if was { grammar::SNAP_OUT } else { grammar::SNAP_IN }) / s };
        let x = self.land(xs, &self.targets.xs, reach(was.0, s.x));
        let y = self.land(ys, &self.targets.ys, reach(was.1, s.y));
        *ui.state::<(bool, bool)>(sid) = (x.is_some(), y.is_some());
        let t = ui.theme;
        let hair = ui.draw.hair();
        let area = self.area;
        if let Some((_, tx)) = x {
            let px = ui.draw.snap(self.map.to_screen(vec2(tx, 0.0)).x);
            ui.draw.rect(rect(px, area.y, hair, area.h), t.osc_guide);
        }
        if let Some((_, ty)) = y {
            let py = ui.draw.snap(self.map.to_screen(vec2(0.0, ty)).y);
            ui.draw.rect(rect(area.x, py, area.w, hair), t.osc_guide);
        }
        vec2(x.map_or(0.0, |x| x.0), y.map_or(0.0, |y| y.0))
    }
}
/// How near to a line the pointer takes it.
const REACH: f32 = 6.0;
/// The same where the pointer is inside the shape: of a small one enough is left that moves it. `half` = its smaller half size in points.
fn reach(inside: bool, half: f32) -> f32 {
    if inside { REACH.min(half * 0.25) } else { REACH }
}
/// A line of a shape that can be pulled.
pub(super) struct PullLine {
    pub part: OscPart,
    /// On the screen, in one piece or several; empty while it is not drawn.
    pub pts: Vec<Vec<Vec2>>,
    pub closed: bool,
    pub name: &'static str,
    pub reach: f32,
}
impl PullLine {
    /// What of it is drawn.
    pub fn pieces(&self) -> impl Iterator<Item = &Vec<Vec2>> {
        self.pts.iter().filter(|p| p.len() > 1)
    }
    /// How far away it is, and the piece and the stretch of it that are the nearest.
    pub fn near(&self, m: Vec2) -> Option<(f32, &[Vec2], usize)> {
        let of = |p| {
            let (d, k, _) = path_distance(p, self.closed, m);
            (d, &p[..], k)
        };
        self.pieces().map(|p| of(p)).min_by(|a, b| a.0.total_cmp(&b.0))
    }
}
/// The line that a press takes.
pub(super) fn nearest(lines: &[PullLine], m: Vec2) -> Option<usize> {
    let far = |l: &PullLine| l.near(m).map_or(f32::MAX, |n| n.0);
    (0..lines.len()).map(|i| (far(&lines[i]), i)).filter(|x| x.0 <= lines[x.1].reach).min_by(|a, b| a.0.total_cmp(&b.0)).map(|x| x.1)
}
/// Cursor over a line: it moves across its direction.
fn across(a: Vec2, b: Vec2) -> Cursor {
    let d = b - a;
    HandleKind::Corner.cursor((-d.x).atan2(d.y).to_degrees())
}
impl OscPart {
    fn key(self) -> u32 {
        match self {
            OscPart::Edge(i) => 0x100 | i as u32,
            OscPart::Softness(i) => 0x200 | i as u32,
            OscPart::Rim => 0x300,
            OscPart::Radius => 0x400,
            OscPart::Segment(i) => 0x1_0000 | i as u32,
            OscPart::Point(i) => 0x2_0000 | i as u32,
            _ => 0,
        }
    }
}
/// Shape of a handle (GT-9).
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum HandleKind {
    Corner,
    Side { vertical: bool },
    Disc,
    Cross,
    Diamond,
    Point { selected: bool },
    Arm,
    Slit,
}
impl HandleKind {
    fn size(self) -> f32 {
        match self {
            HandleKind::Corner | HandleKind::Side { .. } | HandleKind::Disc => 9.0,
            HandleKind::Cross => 13.0,
            HandleKind::Diamond | HandleKind::Point { .. } => 7.0,
            HandleKind::Arm => 6.0,
            HandleKind::Slit => 5.0,
        }
    }
    fn cursor(self, angle: f32) -> Cursor {
        let dir = |deg: f32| {
            let d = deg.rem_euclid(180.0);
            match d {
                x if !(22.5..157.5).contains(&x) => Cursor::ResizeH,
                x if x < 67.5 => Cursor::ResizeNwse,
                x if x < 112.5 => Cursor::ResizeV,
                _ => Cursor::ResizeNesw,
            }
        };
        match self {
            HandleKind::Corner => dir(angle),
            HandleKind::Side { vertical } => dir(angle + if vertical { 0.0 } else { 90.0 }),
            HandleKind::Disc => Cursor::Icon("rotate", 12.0, 12.0),
            HandleKind::Slit => Cursor::ResizeH,
            _ => Cursor::Crosshair,
        }
    }
}
/// Drag in progress.
#[derive(Clone)]
pub(super) struct Drag<T> {
    pub part: OscPart,
    pub start: T,
    last: T,
    pub travel: Travel,
    /// Accumulated rotation in degrees.
    pub turn: f32,
    began: bool,
    copy: bool,
}
/// Pointer state of a drag handed to the geometry function.
pub(super) struct Pull {
    /// Press position and travelled (slowed) position on screen.
    pub from: Vec2,
    pub to: Vec2,
    /// Travel in picture pixels.
    pub d: Vec2,
    pub turn: f32,
    pub mods: Mods,
}
/// Run the drag of one control: `parts` are the responses of its handles in this pass, `apply` computes the geometry.
pub(super) fn drive<T: Clone + PartialEq + 'static>(
    ui: &mut Ui,
    g: &Gizmos,
    id: Id,
    parts: &[(OscPart, Response)],
    cur: &T,
    pivot: impl Fn(&T) -> Vec2,
    apply: impl Fn(&mut Ui, &T, OscPart, &Pull) -> T,
) -> Option<OscEdit<T>> {
    let did = id.child("drag");
    for (p, o) in parts {
        if o.drag_started && o.button == MouseButton::Left {
            *ui.state::<Option<Drag<T>>>(did) = Some(Drag {
                part: *p,
                start: cur.clone(),
                last: cur.clone(),
                travel: Travel::default(),
                turn: 0.0,
                began: false,
                copy: false,
            });
        }
    }
    let mut dr = ui.state::<Option<Drag<T>>>(did).clone()?;
    // a line and its handle do the same: the one that was pressed
    let of = || parts.iter().filter(|p| p.0 == dr.part);
    let Some((_, o)) = of().find(|p| p.1.held || p.1.dragging || p.1.drag_ended).or_else(|| of().next()) else {
        *ui.state::<Option<Drag<T>>>(did) = None;
        return dr.began.then_some(OscEdit { value: dr.last, part: dr.part, phase: EditPhase::End, copy: dr.copy });
    };
    let m = ui.input.mods;
    if ui.input.take(Mods::NONE, Key::Escape) {
        *ui.state::<Option<Drag<T>>>(did) = None;
        ui.release();
        ui.relayout();
        return dr.began.then_some(OscEdit { value: dr.start, part: dr.part, phase: EditPhase::Cancel, copy: false });
    }
    if o.drag_ended || (!o.held && !o.dragging) {
        *ui.state::<Option<Drag<T>>>(did) = None;
        return dr.began.then_some(OscEdit { value: dr.last, part: dr.part, phase: EditPhase::End, copy: grammar::makes_copy(m) });
    }
    dr.travel.add(o.delta, m);
    let c = g.map.to_screen(pivot(&dr.start));
    if o.delta != vec2(0.0, 0.0) {
        let on = |p: Vec2| if g.map.warp.is_some() { g.map.to_picture(p) - pivot(&dr.start) } else { p - c };
        let a = |p: Vec2| on(p).y.atan2(on(p).x);
        let mut da = a(ui.input.mouse) - a(ui.input.mouse - o.delta);
        da -= (da / std::f32::consts::TAU).round() * std::f32::consts::TAU;
        dr.turn += da.to_degrees() * if grammar::careful(m) { grammar::FINE } else { 1.0 };
    }
    // the whole of it moves in the frame, also where its plane is tilted; a part of it moves on the plane
    let whole = matches!(dr.part, OscPart::Body | OscPart::Anchor);
    let d = if whole { g.map.travel_whole(o.origin, dr.travel.total) } else { g.map.travel_from(o.origin, dr.travel.total) };
    let pull = Pull { from: o.origin, to: o.origin + dr.travel.total, d, turn: dr.turn, mods: m };
    let start = dr.start.clone();
    let v = apply(ui, &start, dr.part, &pull);
    let mut out = None;
    dr.copy = grammar::makes_copy(m);
    if v != dr.last {
        out = Some(OscEdit {
            value: v.clone(),
            part: dr.part,
            phase: if dr.began { EditPhase::Change } else { EditPhase::Begin },
            copy: dr.copy,
        });
        dr.began = true;
        dr.last = v;
    }
    *ui.state::<Option<Drag<T>>>(did) = Some(dr);
    out
}
/// Part being dragged right now.
pub(super) fn dragged_part<T: Clone + 'static>(ui: &mut Ui, id: Id) -> Option<OscPart> {
    ui.state::<Option<Drag<T>>>(id.child("drag")).as_ref().filter(|d| d.began).map(|d| d.part)
}
/// Popover with the numbers of a handle (G-67): returns the edited values and the phase.
pub(super) fn type_numbers(ui: &mut Ui, pid: Id, anchor: Vec2, fields: &mut [(&str, f32, &str)]) -> Option<EditPhase> {
    let a = rect(anchor.x - 6.0, anchor.y - 6.0, 12.0, 12.0);
    ui.popup(pid, &PopupOpts::new(a, 176.0).side(Side::Below).align(0.5), |ui| {
        ui.gap(2.0);
        let mut out = None;
        for (name, v, unit) in fields.iter_mut() {
            let d = ParamDesc::float(name, name).soft(-4000.0, 4000.0).unit(unit).decimals(1).def(*v);
            let o = ui.param_look(Place::Fill, ParamLook::Inline, &d, v);
            if o.changed || o.ended {
                out = Some(match (o.began, o.ended, o.cancelled) {
                    (_, _, true) => EditPhase::Cancel,
                    (true, true, _) => EditPhase::Once,
                    (true, false, _) => EditPhase::Begin,
                    (false, true, _) => EditPhase::End,
                    _ => EditPhase::Change,
                });
            }
        }
        out
    })
    .flatten()
}
pub(super) fn part_name(p: OscPart) -> &'static str {
    match p {
        OscPart::Body => tr("ui.position").text,
        OscPart::Corner(_) | OscPart::Edge(_) | OscPart::Rim => tr("ui.size").text,
        OscPart::Rotate => tr("ui.rotation").text,
        OscPart::Anchor => tr("ui.anchor").text,
        OscPart::Softness(_) => tr("ui.softness").text,
        OscPart::Radius => tr("ui.radius").text,
        OscPart::Point(_) => tr("ui.point").text,
        OscPart::Segment(_) => tr("ui.edge").text,
        OscPart::Arm(..) => tr("ui.arm").text,
    }
}
pub(super) fn rot(v: Vec2, deg: f32) -> Vec2 {
    let (s, c) = deg.to_radians().sin_cos();
    vec2(v.x * c - v.y * s, v.x * s + v.y * c)
}
pub(super) fn swatch_locked(ui: &mut Ui, p: Vec2) {
    let t = ui.theme;
    ui.draw.circle(p, 9.0, t.osc_casing);
    ui.draw.icon(rect(p.x - 6.0, p.y - 6.0, 12.0, 12.0), "lock", 12.0, t.osc_line);
}
/// Distance of a point to a polyline.
pub(super) fn path_distance(pts: &[Vec2], closed: bool, m: Vec2) -> (f32, usize, f32) {
    let n = pts.len();
    let mut best = (f32::MAX, 0, 0.0);
    for i in 0..if closed { n } else { n.saturating_sub(1) } {
        let (a, b) = (pts[i], pts[(i + 1) % n]);
        let e = b - a;
        let w = m - a;
        let t = ((w.x * e.x + w.y * e.y) / (e.x * e.x + e.y * e.y).max(1e-6)).clamp(0.0, 1.0);
        let d = (w - e * t).len();
        if d < best.0 {
            best = (d, i, t);
        }
    }
    best
}
