//! Scrolling, zooming, following the playhead (6.1, 6.3, G-15, G-23, G-39).
use super::Timeline;
use super::geom::{Geom, PPF_MAX, TimeAxis};
use super::prelude::*;
use super::tracks::TrackViews;

#[derive(Default)]
pub struct Nav {
    /// The user scrolled while playing: the view stays where it is until the next start.
    suspended: bool,
    was_playing: bool,
    /// Where playing ended that the view did not follow: coming to rest there is nothing that a command put elsewhere.
    ended: Option<Time>,
    last_t: Time,
    /// The playhead was placed on an axis by hand in this pass: nothing is revealed.
    pub placed: bool,
    /// Track being sized by ⌥-scroll and its exact height.
    size: Option<(Id, f32)>,
    /// What the limits of the zoom come from: timeline, its length and the width of the view. A drag keeps those it began with (G-19).
    limits: Option<Limits>,
    /// Where the thumb of a scrollbar is held.
    grab: Option<f32>,
    /// What is dragged, at the edges.
    reach: Option<Reach>,
}
/// **What is dragged scrolls only where it is meant to** (G-39): it has gone towards that edge since it was taken hold of. Tracks scroll a moment after that, and never while the pointer is over the
/// track that the clip lies on: a clip that is dragged along its own track stays there, wherever it was taken hold of.
#[derive(Copy, Clone, Debug)]
pub(super) struct Reach {
    /// As far up and to the left, and as far down and to the right, as it has been.
    least: Vec2,
    most: Vec2,
    /// So long at an edge at which tracks are scrolled.
    at_edge: f32,
}
impl Reach {
    pub fn new(p: Vec2) -> Reach {
        Reach { least: p, most: p, at_edge: 0.0 }
    }
    /// How far the view goes in this time, in points: along the time, the tracks above the divider (more: further down) and those below it (more: further up). `tracks`: they scroll as well; `own`: from where
    /// to where the track lies that the clip is on.
    pub fn by(&mut self, g: &Geom, p: Vec2, dt: f32, tracks: bool, own: Option<(f32, f32)>) -> [f32; 3] {
        self.least = vec2(self.least.x.min(p.x), self.least.y.min(p.y));
        self.most = vec2(self.most.x.max(p.x), self.most.y.max(p.y));
        let (e, far) = (grammar::AUTOSCROLL_EDGE, grammar::AUTOSCROLL_TOWARDS);
        let (back, on) = (self.most.x - p.x, p.x - self.least.x);
        // (at the very edge, which may be that of the display, there is no further)
        let on = on >= far || on > 1.0 && p.x >= g.video.r() - 2.0;
        let back = back >= far || back > 1.0 && p.x <= g.video.x + 2.0;
        let x = if on { depth(p.x - (g.video.r() - e)) } else { 0.0 } - if back { depth(g.video.x + e - p.x) } else { 0.0 };
        let mut y = [0.0; 2];
        if tracks && p.x > g.video.x && own.is_none_or(|(a, b)| p.y < a || p.y >= b) {
            let up = self.most.y - p.y >= far;
            let down = p.y - self.least.y >= far;
            if up {
                y[0] -= depth(g.video.y + e - p.y);
                y[1] -= if p.y < g.divider.cy() { 0.0 } else { depth(g.audio.y + e - p.y) }
            }
            if down {
                y[1] += depth(p.y - (g.audio.b() - e));
                y[0] += if p.y < g.divider.cy() { depth(p.y - (g.video.b() - e)) } else { 0.0 }
            }
        }
        let waits = y != [0.0; 2] && self.at_edge < grammar::HOLD;
        self.at_edge = if y == [0.0; 2] { 0.0 } else { self.at_edge + dt };
        if waits { [x * dt, 0.0, 0.0] } else { [x * dt, y[0] * dt, y[1] * dt] }
    }
    /// It is at an edge, and nothing has come of it yet.
    pub fn waits(&self) -> bool {
        self.at_edge > 0.0
    }
}
#[derive(Copy, Clone, PartialEq)]
struct Limits {
    seq: Id,
    /// Frames of content.
    len: f64,
    /// Points per frame that show all of it.
    least: f64,
    empty: bool,
}
impl Nav {
    /// The view was moved by hand.
    pub fn by_hand(&mut self, s: &Session) {
        if s.f.playing && s.tl.follow != Follow::Off {
            self.suspended = true;
        }
    }
    pub fn suspended(&self) -> bool {
        self.suspended
    }
}
/// Points per second that shows the whole timeline; an empty one shows a minute.
pub fn fit_scale(seq: &Sequence, w: f32) -> f64 {
    let d = match seq.duration().secs() {
        d if d <= 0.0 => 54.0,
        d => d.max(1.0),
    };
    (0.9 * w.max(1.0) as f64 / d).min(PPF_MAX * seq.rate.fps())
}
/// New zoom around the playhead when it is visible, else around the centre.
pub fn zoom_to(s: &mut Session, scale: f64) {
    let Some(q) = s.seq().cloned() else { return };
    let w = s.tl.width.max(1.0);
    let scale = scale.clamp(fit_scale(&q, w), PPF_MAX * q.rate.fps());
    let x = s.tl.x(s.f.t);
    let x = if (0.0..=w).contains(&x) { x } else { w * 0.5 };
    let t = s.tl.t(x);
    s.tl.scale = scale;
    s.tl.origin = (t - Time::from_secs(x as f64 / scale)).max(Time::ZERO);
}
/// Along the time, by points.
pub(super) fn scroll_time(s: &mut Session, dx: f32) -> bool {
    let to = (s.tl.origin + Time::from_secs(dx as f64 / s.tl.scale)).max(Time::ZERO);
    std::mem::replace(&mut s.tl.origin, to) != to
}
/// The tracks above the divider by so much further down, those below it by so much further up.
pub(super) fn scroll_tracks(s: &mut Session, g: &Geom, dy: [f32; 2]) -> bool {
    let to = ((s.tl.scroll_video - dy[0]).clamp(0.0, g.scroll_room(true)), (s.tl.scroll_audio + dy[1]).clamp(0.0, g.scroll_room(false)));
    let was = (s.tl.scroll_video, s.tl.scroll_audio);
    (s.tl.scroll_video, s.tl.scroll_audio) = to;
    was != to
}
fn depth(d: f32) -> f32 {
    if d <= 0.0 { 0.0 } else { grammar::AUTOSCROLL_MIN + (grammar::AUTOSCROLL_MAX - grammar::AUTOSCROLL_MIN) * (d / grammar::AUTOSCROLL_EDGE).min(1.0) }
}
impl Timeline {
    /// Moves the view; afterwards `g.ax` and the scroll positions are those of this pass.
    pub(super) fn navigate(&mut self, ui: &mut Ui, s: &mut Session, seq: &SequenceRef, g: &mut Geom) {
        let rate = seq.rate;
        let w = g.video.w.max(1.0) as f64;
        let dragging = self.drag.is_some() || self.band.is_some() || self.ruler.scrubbing || self.keyrows.input.busy();
        let dnd = ui.dragged::<ObjDrag>().is_some() && ui.over(g.panel) || ui.input.files.is_some() && ui.over(g.panel);
        let least = fit_scale(seq, g.video.w) / rate.fps();
        let len = match rate.to_frame_round(seq.duration()) {
            0 => w / least * 0.9,
            n => n.max(rate.nominal()) as f64,
        };
        let empty = seq.duration() == Time::ZERO;
        let mut k = Limits { seq: seq.id, len, least, empty };
        match self.nav.limits.filter(|l| l.seq == seq.id) {
            // the scale is frozen while something is dragged, also when that makes the timeline longer or shorter
            Some(l) if dragging || dnd || s.dragging() => k = l,
            // a view that shows everything goes on to do so
            Some(l) if l != k && (s.tl.scale / rate.fps() <= l.least * 1.0001 || l.empty && !empty) => {
                s.tl.scale = k.least * rate.fps();
                s.tl.origin = Time::ZERO;
                g.ax = TimeAxis::new(rate, &s.tl, g.video, ui.draw.scale);
                ui.relayout();
            }
            _ => {}
        }
        self.nav.limits = Some(k);
        let Limits { len, least, .. } = k;
        let ppf = g.ax.ppf.clamp(least, PPF_MAX);
        let vis = w / ppf;
        // room behind the end: a tenth when everything is shown, half of the view when zoomed in
        let slack = vis * (0.1 + 0.4 * (1.0 - vis * 0.9 / len)).clamp(0.1, 0.5);
        let mut content = len + slack;
        if dragging || dnd {
            content = content.max(g.ax.origin + vis + 2.0);
        }
        let area = rect(g.video.x, g.ruler.y, g.video.w, g.audio.b() - g.ruler.y);
        let head = g.ax.x(s.f.t);
        let anchor = (head >= area.x && head <= area.r()).then(|| vec2(head, area.cy()));
        let o = NavOpts {
            axes: Axes::X,
            min: (least, 1.0),
            max: (PPF_MAX, 1.0),
            // (under a fixed playhead it is the time that is scrolled, from its beginning to its end)
            content: Some(if s.prefs.timeline_fixed_playhead { rect(-1e7, -1e6, 2e7, 2e6) } else { rect(0.0, -1e6, content as f32, 2e6) }),
            fit: Some(rect(0.0, 0.0, (len / 0.9) as f32, 1.0)),
            pad: 0.0,
            pan: true,
            key_anchor: anchor,
            own: true,
        };
        let old = View { x: g.ax.origin, y: 0.0, zx: g.ax.ppf, zy: 1.0 };
        let mut v = old;
        let n = ui.canvas("canvas", area, &mut v, &o);
        // (settings: along or across, about the playhead)
        if s.prefs.timeline_scroll == 1 && v.zx == old.zx && v.x != old.x && v.y != 0.0 {
            if ((v.x - old.x) * old.zx).abs() >= v.y.abs() { v.y = 0.0 } else { v.x = old.x }
        }
        if s.prefs.timeline_zoom == 1 && v.zx != old.zx {
            if let Some(a) = anchor {
                let at = old.x + (a.x - area.x) as f64 / old.zx;
                v.x = (at - (a.x - area.x) as f64 / v.zx).max(0.0);
            }
        }
        // the playhead stays in the middle: what is scrolled is the time under it
        if s.prefs.timeline_fixed_playhead && v.zx == old.zx && v.x != old.x && (ui.input.scroll.is_some() || n.panning) && !s.f.playing {
            let t = Time(((g.ax.frames(s.f.t) + v.x - old.x).round().max(0.0) * g.ax.fd).round() as i64).min(seq.duration());
            s.place_playhead(t, true);
            self.nav.placed = true;
            v.x = old.x;
            ui.moved();
            ui.relayout();
        }
        if s.prefs.timeline_fixed_playhead {
            v.x = v.x.max(0.0);
        }
        if (View { y: old.y, ..v }).differs(&old) {
            ui.moved();
        }
        if n.changed && (v.x != old.x || v.zx != old.zx) {
            s.tl.origin = Time((v.x * g.ax.fd).round() as i64);
            s.tl.scale = v.zx * rate.fps();
            if ui.input.scroll.is_some() || n.panning {
                self.nav.by_hand(s);
            }
        }
        // each side scrolls on its own
        let mut dy = [0.0f32; 2];
        if v.y != 0.0 {
            dy[(ui.input.mouse.y >= g.divider.cy()) as usize] += v.y as f32;
        }
        for (i, r) in [g.video_head, g.audio_head].into_iter().enumerate() {
            let id = ui.make_id(("head-scroll", i));
            let o = ui.interact(r, id, Sense::SCROLL | Sense::THROUGH);
            dy[i] -= o.scroll.y;
        }
        // a drawer whose rows do not all fit scrolls first
        if dy != [0.0; 2] && ui.input.scroll.is_some() {
            g.place(seq, &s.tl, &self.views);
            let p = ui.input.mouse;
            if let Some(l) = g.lanes.iter().find(|l| l.drawer.h > 0.0 && p.y >= l.drawer.y && p.y < l.drawer.b() && g.part(l.kind).contains(vec2(g.part(l.kind).x + 1.0, p.y))) {
                let side = (l.kind == TrackKind::Audio) as usize;
                if self.keyrows.scroll_by(l.id, dy[side]) {
                    dy[side] = 0.0;
                    ui.moved();
                    ui.relayout();
                }
            }
        }
        // ⌥-scroll sizes the track under the pointer, and the selected ones with it
        if n.item_scale != 1.0 {
            let y = ui.input.mouse.y;
            let k = g.rows.iter().find(|r| y >= r.2 && y < r.2 + r.3).and_then(|(k, i, ..)| seq.list(*k).get(*i)).cloned();
            g.place(seq, &s.tl, &self.views);
            let k = k.or_else(|| g.lane_at(ui.input.mouse).map(|i| g.lanes[i].track.clone()));
            if let Some(t) = k {
                let h = match self.nav.size {
                    Some((id, h)) if id == t.id => h,
                    _ => self.views.height(&t),
                };
                let h = (h * n.item_scale).clamp(super::geom::H_MIN, super::geom::H_MAX);
                self.nav.size = Some((t.id, h));
                let mut ids = s.ids(Kind::Track);
                if !ids.contains(&t.id) {
                    ids = vec![t.id];
                }
                let h = if grammar::stepped(ui.input.mods) { TrackViews::nearest(h) } else { h };
                for t in ids.into_iter().filter_map(|i| seq.track(i)) {
                    if self.views.height(t) != h {
                        ui.moved();
                    }
                    self.views.set_height(ui, t, h);
                }
            }
        } else if ui.input.scroll.is_none() {
            self.nav.size = None;
        }
        // drags at the edges
        if !(dragging || dnd) {
            self.nav.reach = None
        } else if ui.dt() > 0.0 {
            let p = ui.input.mouse;
            let tracks = self.band.is_some() || self.keyrows.input.busy() || dnd || self.drag.as_ref().is_some_and(|d| d.is_move());
            let own = self.drag.as_ref().and_then(|d| d.own_track()).and_then(|(base, kind, index)| {
                g.place(&base, &s.tl, &self.views);
                g.seen_row(kind, index)
            });
            let start = self.drag.as_ref().map_or(p, |d| d.press);
            let r = self.nav.reach.get_or_insert_with(|| Reach::new(start));
            let [dx, a, b] = r.by(g, p, ui.dt(), tracks, own);
            if dx != 0.0 && (dragging || p.x > g.video.x) && scroll_time(s, dx) {
                ui.repaint();
                ui.relayout();
            }
            dy[0] += a;
            dy[1] += b;
            if r.waits() {
                ui.repaint();
            }
        }
        if scroll_tracks(s, g, dy) {
            ui.moved();
            ui.relayout();
        }
        // the smallest zoom shows everything
        let scale = s.tl.scale.clamp(least * rate.fps(), PPF_MAX * rate.fps());
        if scale != s.tl.scale {
            s.tl.scale = scale;
        }
        s.tl.origin = s.tl.origin.max(Time::ZERO);
        self.follow(ui, s, seq, g);
        g.ax = TimeAxis::new(rate, &s.tl, g.video, ui.draw.scale);
    }
    /// Playing turns pages; a playhead that a command put elsewhere is shown.
    fn follow(&mut self, ui: &mut Ui, s: &mut Session, seq: &Sequence, g: &Geom) {
        let playing = s.f.playing;
        if playing && !self.nav.was_playing {
            self.nav.suspended = false;
        }
        if self.nav.was_playing && !playing && (s.tl.follow == Follow::Off || self.nav.suspended) {
            self.nav.ended = Some(self.nav.last_t);
        }
        // (a transport that is stopped comes to rest on a frame within a moment; one that goes back to where it began does not)
        let rests = self.nav.ended.is_some_and(|t| (s.f.t - t).secs().abs() < 0.25);
        if playing || !rests {
            self.nav.ended = None;
        }
        let placed = std::mem::take(&mut self.nav.placed) || self.ruler.scrubbing || rests;
        let ax = TimeAxis::new(seq.rate, &s.tl, g.video, ui.draw.scale);
        // (where it is drawn: at the beginning of its frame, which may be many points before the moment that plays)
        let at = seq.rate.snap_down(s.f.t);
        let x = ax.xf(ax.frames(at));
        let w = g.video.w;
        let mut to: Option<f64> = None;
        if s.prefs.timeline_fixed_playhead && !self.press_busy() && !self.ruler.scrubbing {
            let f = (ax.frames(at) - 0.5 * w as f64 / ax.ppf).max(0.0);
            if (f - ax.origin).abs() * ax.ppf > 0.5 {
                to = Some(f);
            }
        } else if playing && !self.nav.suspended && !self.press_busy() {
            match s.tl.follow {
                Follow::Off => {}
                Follow::Continuous => to = Some(ax.frames(at) - 0.5 * w as f64 / ax.ppf),
                Follow::Page => {
                    if x >= g.video.r() - 24.0 && x < g.video.r() + w {
                        to = Some(ax.origin + (w as f64 - 24.0) / ax.ppf);
                    } else if x < g.video.x || x >= g.video.r() {
                        to = Some(ax.frames(at) - 0.1 * w as f64 / ax.ppf);
                    }
                }
            }
        } else if !playing && s.f.t != self.nav.last_t && !placed && !self.press_busy() {
            if x < g.video.x || x > g.video.r() - 1.0 {
                to = Some(ax.frames(s.f.t) - 0.5 * w as f64 / ax.ppf);
            }
        }
        if let Some(f) = to {
            s.tl.origin = Time((f.max(0.0) * ax.fd) as i64);
            ui.relayout();
        }
        self.nav.last_t = s.f.t;
        self.nav.was_playing = playing;
    }
    /// Vertical scrollbars of the two halves (C-18) and the edges at which tracks are cut.
    pub(super) fn scrollbars(&mut self, ui: &mut Ui, s: &mut Session, seq: &Sequence, g: &Geom) {
        let t = ui.theme;
        let hair = ui.draw.hair();
        for (video, part, head) in [(true, g.video, g.video_head), (false, g.audio, g.audio_head)] {
            let max = g.scroll_room(video);
            if max <= 0.0 || part.h < 16.0 {
                continue;
            }
            // from the top of the half
            let pos = if video { max - s.tl.scroll_video } else { s.tl.scroll_audio };
            let (top, bottom) = if video { (g.top < part.y, s.tl.scroll_video > 0.0) } else { (pos > 0.0, g.bottom > part.b()) };
            let w = part.r() - head.x;
            if top {
                ui.draw.rect(rect(head.x, part.y, w, hair), t.line_firm);
            }
            if bottom {
                ui.draw.rect(rect(head.x, part.b() - hair, w, hair), t.line_firm);
            }
            // the rows that drawers do not show are part of what the bar goes through
            let (rows, at) = self.hidden_rows(seq, video);
            let (max, pos) = (max + rows, pos + at);
            let track = rect(part.r() - 10.0, part.y + 2.0, 8.0, part.h - 4.0);
            let len = (part.h / (part.h + max) * track.h).clamp(24.0f32.min(track.h), track.h);
            let off = pos / max * (track.h - len);
            let key = if video { "scroll.video" } else { "scroll.audio" };
            let id = ui.make_id(key);
            let o = ui.interact(track.inset2(-2.0, 0.0), id, Sense::CLICK | Sense::DRAG);
            let name = tr(if video { "tl.scroll_video" } else { "tl.scroll_audio" });
            ui.node(id, key, track, Role::Scroll, name.text, |n| n.min_hit = 8.0);
            let m = ui.input.mouse.y - track.y;
            if o.pressed {
                // beside the thumb it pages
                self.nav.grab = if (off..=off + len).contains(&m) { Some(m - off) } else { None };
            }
            // (Esc in the middle: where the tracks stood before the press)
            let mut was = pos;
            let want = if ui.put_back(&o, &mut was) {
                Some(was)
            } else if o.pressed && self.nav.grab.is_none() {
                Some(pos + if m < off { -0.9 * part.h } else { 0.9 * part.h })
            } else if o.dragging {
                self.nav.grab.map(|k| (m - k) / (track.h - len).max(1.0) * max)
            } else {
                None
            };
            if let Some(p) = want.map(|p| p.clamp(0.0, max)) {
                self.scroll_half(s, g, seq, video, p - pos);
                ui.relayout();
            }
            let wide = o.hovered || o.held;
            let w = if wide { 8.0 } else { 6.0 };
            if wide {
                ui.draw.rrect(track, 4.0, t.shade(0.2));
            }
            let c = if o.held {
                t.fill_rest
            } else if o.hovered {
                t.scroll_hover
            } else {
                t.scroll_rest
            };
            ui.draw.boxed_free(rect(track.r() - w, track.y + off, w, len), &BoxStyle::new(c).radius(w * 0.5));
        }
    }
    fn press_busy(&self) -> bool {
        self.drag.is_some() || self.band.is_some() || self.keyrows.input.busy()
    }
    /// Chip that resumes following.
    pub(super) fn follow_chip(&mut self, ui: &mut Ui, s: &Session, g: &Geom) {
        if !(s.f.playing && self.nav.suspended()) {
            return;
        }
        let t = ui.theme;
        let name = tr("tl.follow");
        let w = (ui.draw.text.width(name.text, T10.weight(500)) + 12.0).ceil();
        let r = rect(g.ruler.r() - w - 4.0, g.ruler.y + 7.0, w, 14.0);
        let id = ui.make_id("follow");
        let o = ui.interact(r, id, Sense::PART);
        ui.draw.rrect(r, 7.0, if o.hovered { t.bg_on } else { t.bg_raised });
        ui.draw.text_in(r, name.text, T10.weight(500), if o.hovered { t.text_1 } else { t.text_2 }, Align::Center);
        ui.node(id, "follow", r, Role::Button, name.text, |n| n.min_hit = 14.0);
        if o.clicked {
            self.nav.suspended = false;
            ui.relayout();
        }
    }
    /// ⇧Z: what is selected fills the view.
    pub(super) fn zoom_to_subject(&mut self, ui: &mut Ui, s: &mut Session, g: &Geom) {
        let mut v: Vec<(Time, Time)> = s.sel.iter().filter_map(|o| s.extent(o)).collect();
        if v.is_empty() {
            v.extend(s.clip_under_playhead().map(|c| (c.start, c.end())));
        }
        let (Some(a), Some(b)) = (v.iter().map(|x| x.0).min(), v.iter().map(|x| x.1).max()) else { return };
        let d = (b - a).secs().max(1e-3);
        let Some(q) = s.seq() else { return };
        let scale = (0.9 * g.video.w as f64 / d).min(PPF_MAX * q.rate.fps());
        s.tl.scale = scale;
        s.tl.origin = (a - Time::from_secs(0.05 * g.video.w as f64 / scale)).max(Time::ZERO);
        ui.relayout();
    }
}
