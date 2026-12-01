//! The one canvas navigation shared by timeline, node graph, curve editor, scopes and viewer (G-15, G-23, 7.3): two-finger pan, pinch or
//! ⌘-scroll zoom around the pointer, Space or middle drag, and the view commands for the panel under the pointer: `view.fit` (again:
//! back; held: zoom to a rectangle), `view.zoomIn`, `view.zoomOut`.
use super::input::{Key, Mods, MouseButton};
use super::interact::{Active, Hit};
use super::layout::RectExt;
use super::{CmdPhase, Cursor, Id, IdKey, Sense, Ui, grammar};
use pn_base::{Rect, Vec2, rect, vec2};

/// World → screen: `(world - pos) * zoom + area.origin`.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct View {
    pub x: f64,
    pub y: f64,
    pub zx: f64,
    pub zy: f64,
}
impl Default for View {
    fn default() -> Self {
        View { x: 0.0, y: 0.0, zx: 1.0, zy: 1.0 }
    }
}
impl View {
    pub fn sx(&self, area: Rect, x: f64) -> f32 {
        ((x - self.x) * self.zx) as f32 + area.x
    }
    pub fn sy(&self, area: Rect, y: f64) -> f32 {
        ((y - self.y) * self.zy) as f32 + area.y
    }
    pub fn to_screen(&self, area: Rect, p: (f64, f64)) -> Vec2 {
        vec2(self.sx(area, p.0), self.sy(area, p.1))
    }
    pub fn to_world(&self, area: Rect, p: Vec2) -> (f64, f64) {
        ((p.x - area.x) as f64 / self.zx + self.x, (p.y - area.y) as f64 / self.zy + self.y)
    }
    pub fn rect(&self, area: Rect, r: Rect) -> Rect {
        rect(self.sx(area, r.x as f64), self.sy(area, r.y as f64), (r.w as f64 * self.zx) as f32, (r.h as f64 * self.zy) as f32)
    }
    /// Can the difference be seen?
    pub fn differs(&self, o: &View) -> bool {
        let far = |a: f64, b: f64, z: f64| ((a - b) * z).abs() > 0.01;
        let zoomed = |a: f64, b: f64| (a / b - 1.0).abs() > 1e-6;
        far(self.x, o.x, self.zx) || far(self.y, o.y, self.zy) || zoomed(self.zx, o.zx) || zoomed(self.zy, o.zy)
    }
    /// Multiply the zoom keeping the world point under `p` in place.
    pub fn zoom_at(&mut self, area: Rect, p: Vec2, kx: f64, ky: f64) {
        let w = self.to_world(area, p);
        self.zx *= kx;
        self.zy *= ky;
        self.x = w.0 - (p.x - area.x) as f64 / self.zx;
        self.y = w.1 - (p.y - area.y) as f64 / self.zy;
    }
    /// Show a world rect centered with padding.
    pub fn fit(&mut self, area: Rect, world: Rect, o: &NavOpts) {
        let (w, h) = ((area.w - 2.0 * o.pad).max(1.0) as f64, (area.h - 2.0 * o.pad).max(1.0) as f64);
        let kx = (w / world.w.max(1e-6) as f64).clamp(o.min.0, o.max.0);
        let ky = (h / world.h.max(1e-6) as f64).clamp(o.min.1, o.max.1);
        match o.axes {
            Axes::Uniform => {
                let k = kx.min(ky);
                (self.zx, self.zy) = (k, k);
            }
            Axes::X => self.zx = kx,
            Axes::Y => self.zy = ky,
            Axes::Free => (self.zx, self.zy) = (kx, ky),
        }
        if o.axes != Axes::Y {
            self.x = world.x as f64 + world.w as f64 * 0.5 - area.w as f64 * 0.5 / self.zx;
        }
        if o.axes != Axes::X {
            self.y = world.y as f64 + world.h as f64 * 0.5 - area.h as f64 * 0.5 / self.zy;
        }
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Axes {
    /// Both axes zoom together.
    #[default]
    Uniform,
    /// Only x zooms; y scrolls with zoom 1 (timeline).
    X,
    Y,
    /// Independent axes zoomed together (curve editor).
    Free,
}
#[derive(Copy, Clone, Debug)]
pub struct NavOpts {
    pub axes: Axes,
    pub min: (f64, f64),
    pub max: (f64, f64),
    /// World bounds: panning stops when the content would leave the area.
    pub content: Option<Rect>,
    /// What `view.fit` and smart zoom show; defaults to the content.
    pub fit: Option<Rect>,
    pub pad: f32,
    /// Plain scrolling pans.
    pub pan: bool,
    /// Where key zoom is centered (playhead); default is the middle of the area.
    pub key_anchor: Option<Vec2>,
    /// The caller decides what becomes of the view, and says `Ui::moved` when something does.
    pub own: bool,
}
impl Default for NavOpts {
    fn default() -> Self {
        NavOpts {
            axes: Axes::Uniform,
            min: (0.05, 0.05),
            max: (64.0, 64.0),
            content: None,
            fit: None,
            pad: 16.0,
            pan: true,
            key_anchor: None,
            own: false,
        }
    }
}
/// Result of one pass of canvas navigation.
#[derive(Copy, Clone, Debug)]
pub struct Nav {
    pub id: Id,
    pub changed: bool,
    /// A pan drag is in progress.
    pub panning: bool,
    pub fitted: bool,
    /// ⌥-scroll: factor for the size of the surface's items (track height, card size). 1 = none.
    pub item_scale: f32,
}
#[derive(Default)]
struct NavState {
    /// View before the last fit (pressing again goes back).
    before: Option<View>,
    /// Zoom rectangle origin while `view.fit` is held.
    band: Option<Vec2>,
    lock: Option<bool>,
    scrolled: Vec2,
}
impl Ui {
    /// Run canvas navigation. Call before the canvas' own items so that Space and middle drags win over them.
    pub fn canvas(&mut self, key: impl IdKey, area: Rect, v: &mut View, o: &NavOpts) -> Nav {
        let id = self.make_id(key);
        let old = *v;
        let layer = self.cur_layer();
        let vis = area.intersect(&self.draw.clip_rect());
        let can = match o.content {
            Some(c) if o.pan => {
                let room = |pos: f64, z: f64, lo: f32, len: f32, view: f32| {
                    let pad = o.pad as f64 / z;
                    (pos > lo as f64 - pad + 1e-9 + 0.5 / z, pos + (view as f64) / z + 0.5 / z < (lo + len) as f64 + pad)
                };
                let (x, y) = (room(v.x, v.zx, c.x, c.w, area.w), room(v.y, v.zy, c.y, c.h, area.h));
                [x.0, x.1, y.0, y.1]
            }
            _ => [o.pan; 4],
        };
        self.m.hits.push(Hit { id, rect: vis, layer, sense: Sense::SCROLL | Sense::ZOOM | Sense::THROUGH, can, edge: false });
        let mut nav = Nav { id, changed: false, panning: false, fitted: false, item_scale: 1.0 };
        if !self.is_enabled() {
            return nav;
        }
        let zoom = |v: &mut View, p: Vec2, k: f64| {
            let kx = if o.axes == Axes::Y { 1.0 } else { (v.zx * k).clamp(o.min.0, o.max.0) / v.zx };
            let ky = match o.axes {
                Axes::X => 1.0,
                Axes::Uniform => kx,
                _ => (v.zy * k).clamp(o.min.1, o.max.1) / v.zy,
            };
            v.zoom_at(area, p, kx, ky);
        };
        // Scrolling never changes data: it pans, zooms or sizes items.
        if self.m.scroll_target == id {
            if let Some(s) = self.input.scroll {
                let m = self.m.scroll_mods;
                if grammar::scroll_zooms(m) {
                    let k = if s.precise {
                        (s.delta.y as f64 * 0.006).exp()
                    } else {
                        (grammar::WHEEL_ZOOM as f64).powf((s.delta.y / grammar::WHEEL_PAN) as f64)
                    };
                    zoom(v, self.input.mouse, k);
                } else if grammar::scroll_sizes(m) {
                    nav.item_scale = (s.delta.y * 0.006).exp();
                } else if o.pan {
                    let mut d = s.delta;
                    if m.shift() && d.x == 0.0 {
                        d = vec2(d.y, 0.0);
                    }
                    // Axis lock: a gesture that is clearly on one axis stays there.
                    if s.precise {
                        let st = self.state::<NavState>(id);
                        if s.began {
                            st.lock = None;
                            st.scrolled = vec2(0.0, 0.0);
                        }
                        st.scrolled = st.scrolled + vec2(d.x.abs(), d.y.abs());
                        if st.lock.is_none() && st.scrolled.x + st.scrolled.y >= 12.0 {
                            st.lock = if st.scrolled.x > 2.0 * st.scrolled.y {
                                Some(true)
                            } else if st.scrolled.y > 2.0 * st.scrolled.x {
                                Some(false)
                            } else {
                                None
                            };
                        }
                        match st.lock {
                            Some(true) => d.y = 0.0,
                            Some(false) => d.x = 0.0,
                            None => {}
                        }
                    }
                    v.x -= d.x as f64 / v.zx;
                    v.y -= d.y as f64 / v.zy;
                }
            }
        }
        let fit_rect = o.fit.or(o.content);
        let toggle_fit = |ui: &mut Ui, v: &mut View, nav: &mut Nav| {
            let Some(w) = fit_rect else { return };
            let mut f = *v;
            f.fit(area, w, o);
            let st = ui.state::<NavState>(id);
            let same = (f.x - v.x).abs() * f.zx < 1.0 && (f.zx / v.zx - 1.0).abs() < 0.01 && (f.zy / v.zy - 1.0).abs() < 0.01;
            if let (true, Some(b)) = (same, st.before) {
                *v = b;
                st.before = None;
            } else {
                st.before = Some(*v);
                *v = f;
            }
            nav.fitted = true;
        };
        if self.m.zoom_target == id {
            if self.input.magnify != 0.0 {
                zoom(v, self.input.mouse, (1.0 + self.input.magnify as f64).clamp(0.2, 5.0));
            }
            if self.input.smart_zoom {
                toggle_fit(self, v, &mut nav);
            }
        }
        // Space or middle drag pans; holding view.fit drags a zoom rectangle.
        let space = self.key_down(Key::Space) && !self.editing_text();
        let zooming = self.quasimode("view.fit");
        if self.over_free(area) {
            if space {
                self.out.cursor = Cursor::Grab;
            } else if zooming {
                self.out.cursor = Cursor::Icon("zoom", 10.5, 10.5);
            }
        }
        if self.over(area) && self.m.active.is_none() {
            if let Some((b, n)) = self.input.pressed {
                let pan = b == MouseButton::Middle || (b == MouseButton::Left && space);
                if pan || (b == MouseButton::Left && zooming) {
                    self.m.active = Some(Active {
                        id,
                        button: b,
                        origin: self.input.mouse,
                        total: vec2(0.0, 0.0),
                        dragging: true,
                        just_started: false,
                        clicks: n,
                        fresh: true,
                        time: self.input.time,
                        win: self.win,
                    });
                    self.use_quasimode();
                    self.state::<NavState>(id).band = (!pan).then_some(self.input.mouse);
                }
            }
        }
        if let Some(a) = self.m.active.filter(|a| a.id == id) {
            let band = self.state::<NavState>(id).band;
            let up = self.input.released == Some(a.button);
            match band {
                None => {
                    nav.panning = true;
                    self.out.cursor = Cursor::Grabbing;
                    v.x -= self.input.delta.x as f64 / v.zx;
                    v.y -= self.input.delta.y as f64 / v.zy;
                }
                Some(p0) => {
                    let r = Rect::from_points(p0, self.input.mouse);
                    let cancel = self.input.take(Mods::NONE, Key::Escape);
                    if cancel {
                        self.state::<NavState>(id).band = None;
                        self.m.active = None;
                    } else if up {
                        if r.w > 4.0 && r.h > 4.0 {
                            let (a0, a1) = (v.to_world(area, vec2(r.x, r.y)), v.to_world(area, vec2(r.r(), r.b())));
                            let w = rect(a0.0 as f32, a0.1 as f32, (a1.0 - a0.0) as f32, (a1.1 - a0.1) as f32);
                            self.state::<NavState>(id).before = Some(*v);
                            v.fit(area, w, &NavOpts { pad: 0.0, ..*o });
                        }
                        self.state::<NavState>(id).band = None;
                    } else {
                        let t = self.theme;
                        self.overlay(|ui| {
                            ui.draw.push_clip(area);
                            ui.draw.rect(r, crate::Color::white(0.06));
                            let h = ui.draw.hair();
                            ui.draw.dashed_rect(r, h, t.sel_edge.alpha(0.8), 4.0, 3.0, 0.0);
                            ui.draw.pop_clip();
                        });
                    }
                }
            }
            if up {
                self.m.active = None;
            }
        }
        // View commands act on the panel under the pointer (G-15).
        if self.over(area) {
            let c = o.key_anchor.unwrap_or(area.center());
            match self.peek_command() {
                Some(("view.fit", CmdPhase::Press | CmdPhase::Tap)) => {
                    self.command_phase("view.fit");
                    toggle_fit(self, v, &mut nav);
                }
                Some(("view.fit", _)) => {
                    self.command_phase("view.fit");
                }
                Some(("view.zoomIn", CmdPhase::Press)) => {
                    self.command_phase("view.zoomIn");
                    zoom(v, c, grammar::KEY_ZOOM as f64);
                }
                Some(("view.zoomOut", CmdPhase::Press)) => {
                    self.command_phase("view.zoomOut");
                    zoom(v, c, 1.0 / grammar::KEY_ZOOM as f64);
                }
                _ => {}
            }
        }
        v.zx = v.zx.clamp(o.min.0, o.max.0);
        v.zy = v.zy.clamp(o.min.1, o.max.1);
        match o.axes {
            Axes::X => v.zy = 1.0,
            Axes::Y => v.zx = 1.0,
            _ => {}
        }
        if let Some(c) = o.content {
            // Content stays in view; edges stop without bounce.
            let fix = |pos: f64, z: f64, lo: f32, len: f32, view: f32, start: bool| {
                let (vis, pad) = (view as f64 / z, o.pad as f64 / z);
                let (a, b) = (lo as f64 - pad, lo as f64 + len as f64 + pad - vis);
                if b > a {
                    pos.clamp(a, b)
                } else if start {
                    // Time starts at the left.
                    a
                } else {
                    (a + b) * 0.5
                }
            };
            v.x = fix(v.x, v.zx, c.x, c.w, area.w, o.axes == Axes::X);
            v.y = fix(v.y, v.zy, c.y, c.h, area.h, false);
        }
        nav.changed = *v != old;
        // (with one axis the other is the caller's)
        let seen = View { y: if o.axes == Axes::X { old.y } else { v.y }, ..*v };
        if !o.own && seen.differs(&old) {
            self.moved();
        }
        if nav.changed {
            self.relayout();
        }
        nav
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn zoom_keeps_point() {
        let a = rect(100.0, 50.0, 400.0, 300.0);
        let mut v = View { x: 10.0, y: 20.0, zx: 2.0, zy: 2.0 };
        let p = vec2(222.0, 111.0);
        let w = v.to_world(a, p);
        v.zoom_at(a, p, 1.7, 1.7);
        let q = v.to_screen(a, w);
        assert!((q - p).len() < 1e-3);
        let o = NavOpts { pad: 0.0, ..Default::default() };
        v.fit(a, rect(0.0, 0.0, 800.0, 100.0), &o);
        assert!((v.zx - 0.5).abs() < 1e-9 && v.zx == v.zy);
        assert!((v.to_screen(a, (400.0, 50.0)) - a.center()).len() < 1e-3);
    }
}
