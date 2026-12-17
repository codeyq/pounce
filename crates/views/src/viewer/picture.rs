//! The picture of one side: where it lies on the screen (fit, zoom, pan, exact 1:1 on device pixels), how large it is rendered, which frame
//! is shown and how it is drawn. While nothing else changes a frame costs one lookup and one textured quad.
use crate::session::{Axis, Session};
use crate::viewer::state::Resolution;
use pn_base::Id;
use pn_base::*;
use pn_engine::export::ExportSettings;
use pn_engine::playback::{Playback, Refresh, ViewSettings, ViewerFrame};
use pn_gpu::gpu;
use pn_render::Quality;
use pn_render::scopes::Source as Shot;
use pn_render::viewer::{Prepared, Screen, Viewer as Display, ViewerParams};
use pn_ui::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

/// Free surround on every side of a fitted picture.
pub const PAD: f32 = 8.0;
pub const ZOOMS: [f32; 6] = [0.25, 0.5, 1.0, 2.0, 4.0, 8.0];
const MAX_ZOOM: f32 = 8.0;
const MIN_ZOOM: f32 = 0.25;
/// A size that keeps changing (pinch, splitter) is rendered once it has rested this long.
const REST: f64 = 0.1;
/// Frames slower than this while something is dragged are rendered smaller (G-79).
const SLOW: f32 = 0.045;

/// Where a picture is and what it shows, in this frame.
#[derive(Clone)]
pub struct Pic {
    /// Area of the side including the surround.
    pub area: Rect,
    /// The side itself. (Of a photo `area` is what is seen of it, without what is around it.)
    pub side: Rect,
    /// The whole picture on the screen, on device pixels; may reach outside `area`.
    pub rect: Rect,
    /// Size of the frame in its own pixels.
    pub size: Vec2,
    /// Device pixels per picture pixel.
    pub zoom: f32,
    pub fit: bool,
    pub frame: Option<Arc<ViewerFrame>>,
    /// Waiting for the frame for this long.
    pub late: f64,
    /// Smaller or coarser than it will be.
    pub draft: bool,
    /// The output sizing of the timeline, in pixels of the frame: where what lies in the frame is seen.
    pub sized: Option<Warp>,
}
impl Pic {
    /// Of what lies in the picture: clips, windows, outlines.
    pub fn map(&self) -> PictureMap {
        PictureMap { warp: self.sized, view: self.sized, ..self.flat() }
    }
    /// Of a clip: subtitles lie on the sized picture.
    pub fn map_of(&self, q: &pn_model::Sequence, clip: Id) -> PictureMap {
        if self.sized.is_some() && q.subs.iter().any(|t| t.index_of(clip).is_some()) { self.flat() } else { self.map() }
    }
    /// Of the frame itself: guides, the line of a comparison, subtitles.
    pub fn flat(&self) -> PictureMap {
        PictureMap::new(self.rect, self.size)
    }
    /// The place of the picture that is seen at a place of the screen, in fractions of the frame.
    pub fn place(&self, p: Vec2) -> Vec2 {
        let q = self.map().to_picture(p);
        vec2(q.x / self.size.x.max(1.0), q.y / self.size.y.max(1.0))
    }
    /// The visible part of the picture.
    pub fn visible(&self) -> Rect {
        self.rect.intersect(&self.area)
    }
    /// Position in fractions of the frame.
    pub fn frac(&self, p: Vec2) -> Vec2 {
        vec2((p.x - self.rect.x) / self.rect.w.max(1e-3), (p.y - self.rect.y) / self.rect.h.max(1e-3))
    }
    pub fn at(&self, x: f32, y: f32) -> Vec2 {
        vec2(self.rect.x + x * self.rect.w, self.rect.y + y * self.rect.h)
    }
}
/// Display state shared with the closures that draw.
#[derive(Default)]
struct Gpu {
    display: Display,
    ready: Option<Prepared>,
}
/// Draws pictures through the display transform; one per place on the screen that shows a picture.
#[derive(Clone, Default)]
pub struct Painter(Rc<RefCell<Gpu>>);
impl Painter {
    /// Draw `shot` (compared with `still`) inside `clip`. Rects in points.
    pub fn draw(&self, ui: &mut Ui, shot: &Shot, still: Option<&Shot>, base: &ViewerParams, rect: Rect, clip: Rect) {
        self.draw_film(ui, shot, None, still, base, rect, clip)
    }
    /// The same of a film in a window that may not be the one for whose refreshes frames are built: which picture it is says `now` when the window is drawn, for its own next refresh (none:
    /// `shot`).
    #[allow(clippy::too_many_arguments)]
    pub fn draw_film(&self, ui: &mut Ui, shot: &Shot, now: Option<Box<dyn Fn() -> Option<Shot>>>, still: Option<&Shot>, base: &ViewerParams, rect: Rect, clip: Rect) {
        let k = ui.draw.scale;
        let px = |r: Rect| [(r.x * k).round(), (r.y * k).round(), (r.r() * k).round() - (r.x * k).round(), (r.b() * k).round() - (r.y * k).round()];
        let clip = clip.intersect(&ui.draw.clip_rect());
        if clip.is_empty() || !ui.draw.enabled {
            return;
        }
        // (right after the start: the window does not wait for a compiler)
        if pn_render::preparing(pn_render::Made::Viewer) {
            return ui.repaint();
        }
        let p = ViewerParams { rect: px(rect), clip: px(clip), scale_factor: k, ..base.clone() };
        let (shot, still) = (shot.clone(), still.cloned());
        let g = self.0.clone();
        ui.draw.prepass(move |o| {
            let mut g = g.borrow_mut();
            let p = ViewerParams { screen: Screen { wide: o.frame.wide != 0, headroom: o.frame.headroom.max(1.0) }, ..p.clone() };
            let Gpu { display, ready } = &mut *g;
            let shot = now.as_ref().and_then(|f| f()).unwrap_or_else(|| shot.clone());
            *ready = match crate::viewer::guard("viewer.display", || display.prepare(o.cmd, &gpu().main, &shot, still.as_ref(), &p, o.format, o.size)) {
                Some(Ok(r)) => Some(r),
                Some(Err(e)) => {
                    loge!("viewer", "{e:#}");
                    None
                }
                None => {
                    *display = Display::default();
                    None
                }
            };
        });
        let g = self.0.clone();
        ui.draw.hook(clip, move |h| {
            if let Some(r) = &g.borrow().ready {
                crate::viewer::guard("viewer.encode", || r.encode(h.enc));
            }
        });
    }
}
/// The refresh that what is being drawn is for, as far as it is known.
pub fn refresh() -> Option<Refresh> {
    pn_ui::presented::stands().map(|(at, lasts)| Refresh { at, lasts })
}
pub fn shot_of(f: &ViewerFrame, c: &pn_model::ColorSettings) -> Shot {
    let rendering = pn_render::Rendering { drt: pn_color::Drt::parse(&c.drt), peak: f.peak, white: c.paper_white, contrast: c.contrast, ..Default::default() };
    Shot { tex: f.tex.clone(), space: pn_color::space(&f.out_space), rendering }
}

#[derive(Default)]
pub struct Side {
    view: View,
    fit: Option<bool>,
    size: Vec2,
    pub painter: Painter,
    /// What is on the screen of a frame that is there in a smaller size (`Detail`).
    pub detail: Painter,
    asked: Option<Asked>,
    /// Where it lay last: what zoom and place are counted from.
    area: Rect,
    frame: Option<Arc<ViewerFrame>>,
    picked: u64,
    late_since: Option<f64>,
    /// Requested render size and since when the wish differs from it.
    pending: Option<((u32, u32), f64)>,
    /// The size on the screen that the request is for, whole or a fraction of it.
    place: (u32, u32),
    cost: Cost,
    /// Divisor of the render size while playing, chosen by load.
    load: pn_engine::adaptive::Adaptive,
    /// Size that another display needs, and passes until it is forgotten.
    also: ((u32, u32), u32),
    also_in: u64,
    asked_at: u64,
}
#[derive(Clone)]
struct Asked {
    w: u32,
    h: u32,
    quality: Quality,
    bypass: bool,
    proxy: bool,
    key: Option<(Id, Id)>,
    whole: Option<Id>,
    without: Option<(Id, Id)>,
    upto: Option<(Id, Id)>,
    output: Option<&'static str>,
    job: Option<Arc<ExportSettings>>,
}
impl PartialEq for Asked {
    fn eq(&self, o: &Asked) -> bool {
        (self.w, self.h, self.quality, self.bypass, self.proxy, self.key, self.whole, self.without, self.upto, self.output) == (o.w, o.h, o.quality, o.bypass, o.proxy, o.key, o.whole, o.without, o.upto, o.output) && self.job.as_ref().map(Arc::as_ptr) == o.job.as_ref().map(Arc::as_ptr)
    }
}
/// How long a change takes to become visible.
#[derive(Default)]
struct Cost {
    since: Option<f64>,
    secs: f32,
    serial: u64,
    busy_until: f64,
    rev: u64,
    t: Time,
    /// The project it was measured in; another one is not a change of this one.
    opened: Option<u64>,
}
/// What is looked at now.
struct Moment {
    now: f64,
    opened: u64,
    rev: u64,
    t: Time,
    /// The picture that is there; 0: none.
    serial: u64,
    held: bool,
    playing: bool,
}
impl Cost {
    /// Something is being dragged or scrubbed. Measures how long a change takes until it is on the screen; opening a project is none: its first
    /// picture waits for shaders, fonts and files.
    fn motion(&mut self, m: &Moment) -> bool {
        let first = self.opened.replace(m.opened) != Some(m.opened);
        if first {
            *self = Cost { opened: self.opened, serial: m.serial, rev: m.rev, t: m.t, ..Cost::default() };
        }
        if self.rev != m.rev || (!m.playing && self.t != m.t) {
            if m.serial != 0 {
                self.since.get_or_insert(m.now);
            }
            (self.rev, self.t) = (m.rev, m.t);
            if m.held || !m.playing {
                self.busy_until = m.now + 0.15;
            }
        }
        if m.serial != self.serial {
            if let Some(t) = self.since.take() {
                let d = (m.now - t) as f32;
                self.secs = if self.secs == 0.0 { d } else { self.secs + (d - self.secs) * 0.5 };
            }
            self.serial = m.serial;
        }
        if m.playing {
            self.since = None;
        }
        let busy = !m.playing && (m.held || m.now < self.busy_until);
        if !busy && self.since.is_some_and(|t| m.now - t > 1.0) {
            // no picture came of it: the next one is of something else
            self.since = None;
        }
        busy
    }
    /// Divisor of the render size. `sharp`: the picture of this moment is there in its whole size, and is never replaced by a smaller one.
    fn coarse(&self, busy: bool, sharp: bool) -> u32 {
        match busy && !sharp {
            true if self.secs > 4.0 * SLOW => 4,
            true if self.secs > SLOW => 2,
            _ => 1,
        }
    }
}
impl Side {
    pub fn fitted(&self) -> bool {
        self.fit.unwrap_or(true)
    }
    /// The area is another one: what was in its middle is there still.
    pub fn keep_middle(&mut self, area: Rect) {
        if !self.fitted() && self.area.w > 0.0 {
            self.view.x += (self.area.w - area.w) as f64 * 0.5 / self.view.zx;
            self.view.y += (self.area.h - area.h) as f64 * 0.5 / self.view.zy
        }
    }
    pub fn area(&self) -> Rect {
        self.area
    }
    pub fn set_fit(&mut self) {
        self.fit = Some(true);
    }
    /// Another place shows the same frames at this size; call every frame.
    pub fn also(&mut self, frame: u64, w: u32, h: u32) {
        let o = if self.also_in == frame { self.also.0 } else { (0, 0) };
        self.also = (if o.0 > w { o } else { (w, h) }, 120);
        self.also_in = frame;
    }
    /// The size of this frame's picture has been asked for already.
    pub fn asked_in(&self, frame: u64) -> bool {
        self.asked_at == frame
    }
    /// The frame being shown.
    pub fn frame(&self) -> Option<Arc<ViewerFrame>> {
        self.frame.clone()
    }
    /// Device pixels per picture pixel, around a point of the area.
    pub fn set_zoom(&mut self, ui: &mut Ui, area: Rect, z: f32, at: Option<Vec2>) {
        let k = ui.draw.scale;
        let f = z as f64 / (self.view.zx * k as f64);
        self.view.zoom_at(area, at.unwrap_or(area.center()), f, f);
        (self.view.zx, self.view.zy) = ((z / k) as f64, (z / k) as f64);
        self.fit = Some(false);
        ui.relayout();
    }
    /// Show a part of the picture (picture pixels) as large as possible.
    pub fn show_rect(&mut self, ui: &mut Ui, area: Rect, r: Rect) {
        let k = ui.draw.scale;
        let o = NavOpts { min: ((0.02 / k) as f64, (0.02 / k) as f64), max: ((MAX_ZOOM / k) as f64, (MAX_ZOOM / k) as f64), pad: 24.0, ..Default::default() };
        self.view.fit(area, r, &o);
        self.fit = Some(false);
        ui.relayout();
    }
    /// A point of the picture (picture pixels) in the middle of the area.
    pub fn center(&mut self, ui: &mut Ui, area: Rect, at: Vec2) {
        self.view.x = at.x as f64 - area.w as f64 * 0.5 / self.view.zx;
        self.view.y = at.y as f64 - area.h as f64 * 0.5 / self.view.zy;
        ui.relayout();
    }
    /// It is moved by so many points.
    pub fn pull(&mut self, ui: &mut Ui, by: Vec2) {
        if by != vec2(0.0, 0.0) {
            self.view.x -= by.x as f64 / self.view.zx;
            self.view.y -= by.y as f64 / self.view.zy;
            ui.relayout()
        }
    }
    /// Fitted picture in device pixels: (x, y, w, h).
    pub fn fit_px(area: Rect, size: Vec2, k: f32, pad: f32) -> [f32; 4] {
        let (ax, ay) = ((area.x * k).round(), (area.y * k).round());
        let (aw, ah) = ((area.r() * k).round() - ax, (area.b() * k).round() - ay);
        let (iw, ih) = ((aw - 2.0 * (pad * k).round()).max(1.0), (ah - 2.0 * (pad * k).round()).max(1.0));
        let s = (iw / size.x.max(1.0)).min(ih / size.y.max(1.0)).min(MAX_ZOOM);
        let (w, h) = ((size.x * s).round().clamp(1.0, iw), (size.y * s).round().clamp(1.0, ih));
        [ax + ((aw - w) * 0.5).floor(), ay + ((ah - h) * 0.5).floor(), w, h]
    }
    /// Navigation and geometry.
    pub fn layout(&mut self, ui: &mut Ui, key: &str, area: Rect, size: Vec2, pad: f32) -> (Rect, f32) {
        let k = ui.draw.scale;
        self.area = area;
        let content = rect(0.0, 0.0, size.x, size.y);
        let f = Self::fit_px(area, size, k, pad);
        let fz = f[2] / size.x.max(1.0);
        let lo = (fz.min(MIN_ZOOM) / k) as f64;
        let o = NavOpts { min: (lo, lo), max: ((MAX_ZOOM / k) as f64, (MAX_ZOOM / k) as f64), fit: Some(content), pad, ..Default::default() };
        let fit_view = |v: &mut View| {
            (v.zx, v.zy) = ((fz / k) as f64, (fz / k) as f64);
            v.x = (area.x as f64 - (f[0] / k) as f64) / v.zx;
            v.y = (area.y as f64 - (f[1] / k) as f64) / v.zy;
        };
        if self.size != size {
            // another format: what was fitted stays fitted, anything else keeps its zoom
            self.size = size;
            if self.fit.is_none() {
                self.fit = Some(true);
            }
        }
        if self.fitted() {
            fit_view(&mut self.view);
        }
        // a fitted picture lies on device pixels; keeping content in view would move it by a fraction of one
        let o = NavOpts { content: (!self.fitted()).then_some(content), own: true, ..o };
        let before = self.view;
        let nav = ui.canvas(key, area, &mut self.view, &o);
        if nav.changed && self.view != before {
            let mut v = self.view;
            fit_view(&mut v);
            let same = (v.zx / self.view.zx - 1.0).abs() < 0.004;
            self.fit = Some(same);
        }
        if self.fitted() {
            fit_view(&mut self.view);
        }
        if self.view.differs(&before) {
            ui.moved();
        }
        if self.fitted() {
            return (rect(f[0] / k, f[1] / k, f[2] / k, f[3] / k), fz);
        }
        let z = self.view.zx as f32 * k;
        let (x, y) = ((self.view.sx(area, 0.0) * k).round(), (self.view.sy(area, 0.0) * k).round());
        let (w, h) = ((size.x * z).round().max(1.0), (size.y * z).round().max(1.0));
        (rect(x / k, y / k, w / k, h / k), z)
    }
    #[allow(clippy::too_many_arguments)]
    /// The frame to show and how it is being rendered. `rect` = the picture on the screen in points; `key` = show the key of this node, `upto` = its output.
    pub fn update(&mut self, ui: &mut Ui, s: &mut Session, pb: &Arc<Playback>, rect: Rect, size: Vec2, key: Option<(Id, Id)>, upto: Option<(Id, Id)>, job: Option<Arc<ExportSettings>>) -> (Option<Arc<ViewerFrame>>, f64, bool) {
        let now = ui.time();
        self.asked_at = ui.frame_no();
        if self.picked != ui.frame_no() || self.frame.is_none() {
            self.picked = ui.frame_no();
            self.frame = pb.current_for(refresh());
            // (one that is drawn in another window is told of when that is drawn: `Viewer::reference`)
            if let Some(f) = self.frame.as_ref().filter(|_| pb.is_playing() && ui.window_id() == pn_ui::presented::window()) {
                pn_ui::presented::draws(f.serial);
                pb.draws(f)
            }
            if pb.checks() {
                for (serial, host) in pn_ui::presented::take() {
                    pb.came(serial, host)
                }
            }
        }
        let Some(seq) = pb.sequence() else {
            self.frame = None;
            return (None, 0.0, false);
        };
        let st = pb.state();
        let k = ui.draw.scale;
        // ---------------------------------------------------------------- how large
        let (pw, ph) = ((rect.w * k).round() as u32, (rect.h * k).round() as u32);
        // (no picture has more than 16384 pixels on a side)
        let most = (16384.0 / size.x.max(size.y)).min(1.0);
        let (fw, fh) = ((size.x * most) as u32, (size.y * most) as u32);
        let mut full = if pw <= fw && ph <= fh { (pw.max(16), ph.max(16)) } else { (fw.max(16), fh.max(16)) };
        if self.also.1 > 0 {
            self.also.1 -= 1;
            let (w, h) = self.also.0;
            if w > full.0 {
                full = (w.min(fw).max(16), h.min(fh).max(16));
            }
        }
        if s.viewer.fine > 0 && std::ptr::eq(&**pb, &**(if s.viewer_axis() == Axis::Source { &s.app.engine.source } else { s.playback() })) {
            s.viewer.fine -= 1;
            full = (fw.max(16), fh.max(16));
        }
        let shown = pb.peeked().filter(|_| !st.playing).unwrap_or(st.t);
        let f = seq.rate.to_frame(shown);
        // typing is one step as well, but the picture has all the time between two keys
        let held = s.dragging() && s.viewer.text.is_none();
        let serial = self.frame.as_ref().map_or(0, |f| f.serial);
        // not `s.f.rev`, which counts saves too: they change no picture
        let rev = s.app.engine.doc.revision();
        let busy = self.cost.motion(&Moment { now, opened: s.f.opened, rev, t: st.t, serial, held, playing: st.playing });
        let sharp = self.frame.as_ref().is_some_and(|v| (v.seq, v.frame, v.rev) == (seq.id, f, rev) && (v.detail.is_some() || v.tex.width() >= full.0 && v.tex.height() >= full.1));
        let divisor = if st.playing { self.playing_divisor(s, pb, now) } else { 1 };
        if st.playing {
            s.viewer.divisor = divisor;
        }
        let coarse = self.cost.coarse(busy, sharp);
        let d = divisor.max(coarse);
        let want = ((full.0 / d).max(16), (full.1 / d).max(16));
        let current = self.asked.as_ref().map(|a| (a.w, a.h));
        let mut ask = want;
        if let (Some(cur), false) = (current, current == Some(want) || d > 1 || self.place == full) {
            // pinch, splitter: wait until the size rests (a fraction of the same size is refined at once)
            let since = match self.pending {
                Some((w, t)) if w == want => t,
                _ => {
                    self.pending = Some((want, now));
                    now
                }
            };
            let aspect = |a: (u32, u32)| a.0 as f32 / a.1.max(1) as f32;
            let same_shape = (aspect(cur) / aspect(want) - 1.0).abs() < 0.02;
            if now - since < REST && same_shape && self.frame.is_some() {
                ask = cur;
                ui.repaint_after((REST - (now - since)) as f32 + 0.002);
            }
        } else {
            self.pending = None;
        }
        if ask == want {
            self.place = full;
        }
        let a = Asked { w: ask.0, h: ask.1, quality: if coarse > 1 { Quality::Draft } else { Quality::Normal }, bypass: s.toggles.bypass, proxy: s.toggles.proxy, key, whole: super::pan::editing(s, ui).or_else(|| crate::photo_crop::editing(s)).or_else(|| crate::photo_guides::on(s)), without: s.without.filter(|_| !st.playing), upto, output: crate::photo_proof::output(s).filter(|_| Arc::ptr_eq(pb, &s.app.engine.playback)), job };
        // (those who see it elsewhere may have had it drawn for them while no window showed it)
        if self.asked.as_ref() != Some(&a) || !pb.in_window() {
            pb.set_view(ViewSettings { w: a.w, h: a.h, quality: a.quality, bypass: a.bypass, proxy: a.proxy, key: a.key, only: a.key.map(|k| k.0).filter(|c| *c != 0), whole: a.whole, without: a.without, upto: a.upto, output: a.output.map(str::to_string), job: a.job.clone(), fewer: divisor as u8, ..pb.view() });
            self.asked = Some(a);
        }
        // ---------------------------------------------------------------- is it there
        // (of an album also of the photo that lies there now: one that was taken out leaves another at its time)
        let there = st.playing || self.frame.as_ref().is_some_and(|v| v.seq == seq.id && v.frame == f && v.photo == pn_engine::photos::of_frame(&seq, shown));
        let late = if there {
            self.late_since = None;
            0.0
        } else {
            let t0 = *self.late_since.get_or_insert(now);
            ui.repaint_after(if now - t0 < 0.1 { 0.1 } else { 0.5 });
            now - t0
        };
        let small = self.frame.as_ref().is_some_and(|v| v.detail.is_none() && v.tex.width() + 1 < full.0.min(want.0 * d));
        let draft = coarse > 1 || divisor > 1 || late > 0.1 || (small && !busy && self.pending.is_none());
        (self.frame.clone(), late, draft)
    }
    /// 1, 2 or 4: smaller when frames are being dropped, larger again after a while without drops.
    fn playing_divisor(&mut self, s: &mut Session, pb: &Playback, now: f64) -> u32 {
        if let Some(d) = s.viewer.resolution.divisor() {
            s.viewer.reached = None;
            return d;
        }
        debug_assert!(s.viewer.resolution == Resolution::Auto);
        let st = pb.stats();
        let wanted = pb.sequence().map_or(0.0, |q| q.rate.fps() as f32);
        let d = self.load.look(now, st.shown, st.dropped, wanted);
        s.viewer.reached = self.load.reached();
        d
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(now: f64, rev: u64, t: i64, serial: u64) -> Moment {
        Moment { now, opened: 1, rev, t: Time(t), serial, held: false, playing: false }
    }
    /// What a change costs is measured on changes: not on the first picture of a project, not on what brings no picture.
    #[test]
    fn opening_and_saving_are_no_slow_changes() {
        let mut c = Cost::default();
        // no picture for 0.32 s: shaders are compiled
        for k in 0..20 {
            assert_eq!((c.motion(&at(k as f64 / 60.0, 7, 5, 0)), c.coarse(true, false)), (false, 1));
        }
        assert!(!c.motion(&at(0.34, 7, 5, 1)));
        // the first step afterwards
        assert!(c.motion(&at(1.0, 7, 6, 1)) && c.coarse(true, false) == 1, "{}", c.secs);
        c.motion(&at(1.02, 7, 6, 2));
        assert!((c.secs - 0.02).abs() < 1e-3 && c.coarse(true, false) == 1);
        // an edit that changes no picture, and a step a minute later
        c.motion(&at(2.0, 8, 6, 2));
        c.motion(&at(3.1, 8, 6, 2));
        c.motion(&at(60.0, 8, 7, 2));
        c.motion(&at(60.02, 8, 7, 3));
        assert!(c.secs < 0.03, "{}", c.secs);
        // another project, with the picture of the one before still there
        let other = |now, serial| Moment { opened: 2, ..at(now, 20, 9, serial) };
        assert!(!c.motion(&other(61.0, 3)) && !c.motion(&other(61.4, 4)) && c.coarse(true, false) == 1);
    }
    /// G-79: slow changes are drawn smaller while they go on; what is there in its whole size stays.
    #[test]
    fn slow_changes_are_drawn_smaller_until_the_picture_is_there() {
        let mut c = Cost::default();
        c.motion(&at(0.0, 1, 0, 1));
        assert!(c.motion(&at(1.0, 1, 1, 1)));
        assert_eq!(c.coarse(true, false), 1, "not known yet");
        // 0.1 s: it is slow. The whole picture is there: nothing smaller is asked for; the next change is drawn at half size
        assert!(c.motion(&at(1.1, 1, 1, 2)));
        assert_eq!((c.coarse(true, true), c.coarse(true, false)), (1, 2));
        c.motion(&at(1.2, 1, 2, 2));
        c.motion(&at(1.7, 1, 2, 3));
        assert_eq!((c.coarse(true, false), c.coarse(true, true), c.coarse(false, false)), (4, 1, 1));
        // held: as long as it lasts
        assert!(c.motion(&Moment { held: true, ..at(9.0, 1, 2, 3) }));
        assert!(!c.motion(&Moment { playing: true, ..at(9.1, 1, 2, 3) }));
    }
    #[test]
    fn fitted_pictures_lie_on_device_pixels() {
        for k in [1.0f32, 2.0, 1.5, 1.25] {
            for (w, h) in [(1061.0f32, 501.0f32), (358.5, 222.0), (742.0, 330.0)] {
                let f = Side::fit_px(rect(10.0, 68.0, w, h), vec2(3840.0, 2160.0), k, PAD);
                assert!(f.iter().all(|v| v.fract() == 0.0), "{f:?}");
                assert!((f[2] / f[3] - 16.0 / 9.0).abs() < 0.01, "{f:?}");
                // at least 8 pt of surround on every side
                let a = [(10.0 * k).round(), (68.0 * k).round(), ((10.0 + w) * k).round(), ((68.0 + h) * k).round()];
                let p = (PAD * k).round();
                assert!(f[0] - a[0] >= p - 1.0 && f[1] - a[1] >= p - 1.0 && a[2] - f[0] - f[2] >= p && a[3] - f[1] - f[3] >= p, "{f:?} {a:?}");
            }
        }
        // the sizes of ui-spec 4.6
        let f = Side::fit_px(rect(0.0, 0.0, 1061.0, 501.0), vec2(3840.0, 2160.0), 1.0, PAD);
        assert_eq!((f[2], f[3]), (862.0, 485.0));
        let f = Side::fit_px(rect(0.0, 0.0, 742.0, 330.0), vec2(3840.0, 2160.0), 1.0, PAD);
        assert_eq!((f[2], f[3]), (558.0, 314.0));
    }
}
