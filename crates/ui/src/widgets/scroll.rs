//! Scroll areas with overlay scrollbars (C-18: there whenever content overflows) and virtualized rows. Positions are f64 so that 100 000 rows stay pixel exact.
use super::*;
use crate::core::interact::Hit;
use crate::core::{Phase, Sense};
use pn_base::{Rect, rect, vec2};

/// Scroll position and extent of one area.
#[derive(Clone, Debug)]
pub struct ScrollState {
    pub x: f64,
    pub y: f64,
    /// Content size of the previous pass.
    pub cw: f64,
    pub ch: f64,
    tx: Option<f64>,
    ty: Option<f64>,
    moved_at: f64,
}
impl Default for ScrollState {
    fn default() -> Self {
        ScrollState { x: 0.0, y: 0.0, cw: 0.0, ch: 0.0, tx: None, ty: None, moved_at: -10.0 }
    }
}
impl Ui {
    pub fn scroll_state(&mut self, id: Id) -> &mut ScrollState {
        self.state(id)
    }
    /// Make a rect of the content being built visible in the enclosing scroll area.
    pub fn reveal(&mut self, r: Rect) {
        self.m.reveal = Some(r);
        self.relayout();
    }
    /// Apply scroll input to an area; returns the offset of the content.
    pub(crate) fn scroll_begin(&mut self, id: Id, r: Rect, content: Option<(f64, f64)>, axes: (bool, bool)) -> (f64, f64) {
        self.focus_scroll_begin(r);
        let mut st = self.state::<ScrollState>(id).clone();
        if let Some((w, h)) = content {
            st.cw = w;
            st.ch = h;
        }
        let (mx, my) = (if axes.0 { (st.cw - r.w as f64).max(0.0) } else { 0.0 }, if axes.1 { (st.ch - r.h as f64).max(0.0) } else { 0.0 });
        let layer = self.cur_layer();
        let vis = r.intersect(&self.draw.clip_rect());
        let can = [st.x > 0.5, st.x < mx - 0.5, st.y > 0.5, st.y < my - 0.5];
        if !vis.is_empty() {
            self.m.hits.push(Hit { id, rect: vis, layer, sense: Sense::SCROLL | Sense::THROUGH, can, edge: false });
        }
        let now = self.time();
        if self.m.scroll_target == id {
            if let Some(s) = self.input.scroll {
                let mut d = s.delta;
                if self.input.mods.shift() && d.x == 0.0 && !s.precise {
                    d = vec2(d.y, 0.0);
                }
                // One-dimensional areas take both wheel axes.
                if axes.0 && !axes.1 && d.x == 0.0 && !s.precise {
                    d = vec2(d.y, 0.0);
                }
                let goes = |p: f64, t: Option<f64>, m: f64, d: f32| {
                    let p = t.unwrap_or(p);
                    ((p - d as f64).clamp(0.0, m) - p).abs() > 0.01
                };
                if goes(st.x, st.tx, mx, d.x) || goes(st.y, st.ty, my, d.y) {
                    self.moved();
                }
                if s.precise {
                    st.x -= d.x as f64;
                    st.y -= d.y as f64;
                    st.tx = None;
                    st.ty = None;
                } else {
                    if d.x != 0.0 {
                        st.tx = Some((st.tx.unwrap_or(st.x) - d.x as f64).clamp(0.0, mx));
                    }
                    if d.y != 0.0 {
                        st.ty = Some((st.ty.unwrap_or(st.y) - d.y as f64).clamp(0.0, my));
                    }
                }
                if d != vec2(0.0, 0.0) || s.phase == Phase::Began {
                    st.moved_at = now;
                }
            }
        }
        let v = self.autoscroll_velocity(r);
        if v != vec2(0.0, 0.0) && (mx > 0.0 || my > 0.0) && self.over(r.inset(-48.0)) {
            let dt = self.dt() as f64;
            st.x += v.x as f64 * dt;
            st.y += v.y as f64 * dt;
            st.moved_at = now;
            self.repaint();
        }
        let (dt, still) = (self.dt(), self.reduced_motion());
        let step = |p: &mut f64, t: &mut Option<f64>| {
            if let Some(to) = *t {
                let k = if still { 1.0 } else { 1.0 - 0.5f64.powf(dt as f64 / 0.035) };
                *p += (to - *p) * k;
                if (to - *p).abs() < 0.5 {
                    *p = to;
                    *t = None;
                }
                true
            } else {
                false
            }
        };
        let moving = step(&mut st.x, &mut st.tx) | step(&mut st.y, &mut st.ty);
        if moving {
            st.moved_at = now;
            self.repaint();
        }
        st.x = st.x.clamp(0.0, mx);
        st.y = st.y.clamp(0.0, my);
        // Whole device pixels: text and hairlines stay crisp while scrolling.
        let s = self.draw.scale as f64;
        let o = ((st.x * s).round() / s, (st.y * s).round() / s);
        *self.state::<ScrollState>(id) = st;
        o
    }
    /// Scrollbar of a canvas that scrolls by itself (timeline, strips): at the trailing edge of `area`, there whenever the content does not fit.
    /// `view` is how much of `content` is visible, `pos` where it begins. True when `pos` changed.
    pub fn scroller(&mut self, key: &str, area: Rect, vertical: bool, content: f64, view: f64, pos: &mut f64) -> bool {
        let id = self.make_id(key);
        let near = self.over(area);
        let moved = self.scroll_thumb(id, area, vertical, content, view, pos, near);
        if moved {
            self.relayout();
        }
        moved
    }
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn scroll_thumb(&mut self, id: Id, area: Rect, vertical: bool, content: f64, view: f64, pos: &mut f64, near: bool) -> bool {
        if content <= view + 0.5 || area.w < 8.0 || area.h < 8.0 {
            return false;
        }
        let max = content - view;
        let track = if vertical {
            rect(area.r() - 10.0, area.y + 2.0, 8.0, area.h - 4.0)
        } else {
            rect(area.x + 2.0, area.b() - 10.0, area.w - 4.0, 8.0)
        };
        let len = if vertical { track.h } else { track.w };
        let thumb_len = ((view / content) as f32 * len).clamp(24.0f32.min(len), len);
        let off = (pos.clamp(0.0, max) / max) as f32 * (len - thumb_len);
        let thumb = if vertical { rect(track.x, track.y + off, 8.0, thumb_len) } else { rect(track.x + off, track.y, thumb_len, 8.0) };
        let hit = track.inset2(if vertical { -2.0 } else { 0.0 }, if vertical { 0.0 } else { -2.0 });
        let o = self.interact(hit, id, Sense::CLICK | Sense::DRAG);
        let m = if vertical { self.input.mouse.y - track.y } else { self.input.mouse.x - track.x };
        let mut moved = false;
        if o.pressed {
            *self.state::<f64>(id) = *pos;
            let grab = if thumb.inset(-2.0).contains(self.input.mouse) { m - off } else { f32::NAN };
            *self.state::<f32>(id) = grab;
            if grab.is_nan() {
                *pos = (*pos + if m < off { -view * 0.9 } else { view * 0.9 }).clamp(0.0, max);
                moved = true;
            }
        }
        let grab = if o.dragging { *self.state::<f32>(id) } else { f32::NAN };
        if self.taken_back(&o) {
            // (Esc in the middle: where it was before the press)
            *pos = self.state::<f64>(id).clamp(0.0, max);
            moved = true;
        } else if o.dragging && !grab.is_nan() {
            *pos = (((m - grab) / (len - thumb_len).max(1.0)) as f64 * max).clamp(0.0, max);
            moved = true;
        }
        let t = self.theme;
        let wide = o.hovered || o.held;
        let w = if wide { 8.0 } else { 6.0 };
        let tr = if vertical { rect(track.r() - w, thumb.y, w, thumb.h) } else { rect(thumb.x, track.b() - w, thumb.w, w) };
        if wide {
            self.draw.rrect(track, 4.0, t.shade(0.2));
        }
        let c = if o.held {
            t.fill_rest
        } else if o.hovered {
            t.scroll_hover
        } else if near {
            t.scroll_rest
        } else {
            t.bg_on
        };
        self.draw.boxed_free(tr, &crate::render::BoxStyle::new(c).radius(w * 0.5));
        let name = crate::i18n::tr("ui.scroller").text;
        let pct = (pos.clamp(0.0, max) / max * 100.0).round();
        self.node(id, if vertical { "sy" } else { "sx" }, track, Role::Scroll, name, |n| {
            n.value(format!("{pct:.0} %"));
        });
        moved
    }
    /// Reveal requests and scrollbars. `used` = content size measured in this pass.
    pub(crate) fn scroll_end(&mut self, id: Id, r: Rect, used: Option<(f64, f64)>, axes: (bool, bool)) {
        self.focus_scroll_end();
        let mut st = self.state::<ScrollState>(id).clone();
        if let Some(q) = self.m.reveal.take() {
            let pad = 4.0f64;
            if axes.1 {
                let (a, b) = ((q.y - r.y) as f64, (q.b() - r.y) as f64);
                let base = st.y;
                if b > r.h as f64 {
                    st.ty = Some(base + b - r.h as f64 + pad);
                }
                if a < 0.0 {
                    st.ty = Some((base + a - pad).max(0.0));
                }
            }
            if axes.0 {
                let (a, b) = ((q.x - r.x) as f64, (q.r() - r.x) as f64);
                let base = st.x;
                if b > r.w as f64 {
                    st.tx = Some(base + b - r.w as f64 + pad);
                }
                if a < 0.0 {
                    st.tx = Some((base + a - pad).max(0.0));
                }
            }
            // Far away: jump to two views before it and glide the rest.
            for (p, t, view) in [(&mut st.x, st.tx, r.w), (&mut st.y, st.ty, r.h)] {
                let far = 2.0 * view as f64;
                if let Some(t) = t.filter(|t| (t - *p).abs() > far) {
                    *p = t - far * (t - *p).signum();
                    self.relayout();
                }
            }
            if st.tx.is_some() || st.ty.is_some() {
                self.repaint();
            }
        }
        if let Some((w, h)) = used {
            if (st.cw - w).abs() > 0.5 || (st.ch - h).abs() > 0.5 {
                let shrunk = w < st.cw - 0.5 || h < st.ch - 0.5;
                st.cw = w;
                st.ch = h;
                if shrunk {
                    self.relayout();
                }
            }
        }
        let now = self.time();
        let near = self.over(r) || now - st.moved_at < 0.8;
        if now - st.moved_at < 0.8 {
            self.repaint_after((0.8 - (now - st.moved_at)) as f32 + 0.01);
        }
        // What is cut at an edge is marked by a line there (C-18).
        let (line, hair) = (self.surface().line, self.draw.hair());
        if axes.1 {
            if st.y > 0.5 {
                self.draw.hline(r.x, r.y, r.w, line);
            }
            if st.ch - r.h as f64 - st.y > 0.5 {
                self.draw.hline(r.x, r.b() - hair, r.w, line);
            }
        }
        if axes.0 {
            if st.x > 0.5 {
                self.draw.vline(r.x, r.y, r.h, line);
            }
            if st.cw - r.w as f64 - st.x > 0.5 {
                self.draw.vline(r.r() - hair, r.y, r.h, line);
            }
        }
        let both = axes.0 && axes.1 && st.cw > r.w as f64 + 0.5 && st.ch > r.h as f64 + 0.5;
        let trim = if both { 10.0 } else { 0.0 };
        for vertical in [true, false] {
            let (on, content) = if vertical { (axes.1, st.ch) } else { (axes.0, st.cw) };
            if !on {
                continue;
            }
            let area = if vertical { rect(r.x, r.y, r.w, r.h - trim) } else { rect(r.x, r.y, r.w - trim, r.h) };
            let view = if vertical { r.h } else { r.w } as f64;
            let mut pos = if vertical { st.y } else { st.x };
            let bid = id.child(if vertical { "sy" } else { "sx" });
            if self.scroll_thumb(bid, area, vertical, content, view, &mut pos, near) {
                if vertical {
                    (st.y, st.ty) = (pos, None);
                } else {
                    (st.x, st.tx) = (pos, None);
                }
                st.moved_at = now;
                self.relayout();
            }
        }
        *self.state::<ScrollState>(id) = st;
    }
}

/// Scrolling container for flow content.
pub struct ScrollArea<'a> {
    key: &'a str,
    axes: (bool, bool),
    pad: f32,
    gap: f32,
}
impl<'a> ScrollArea<'a> {
    pub fn vertical(key: &'a str) -> Self {
        ScrollArea { key, axes: (false, true), pad: 0.0, gap: 6.0 }
    }
    pub fn horizontal(key: &'a str) -> Self {
        ScrollArea { axes: (true, false), ..Self::vertical(key) }
    }
    pub fn both(key: &'a str) -> Self {
        ScrollArea { axes: (true, true), ..Self::vertical(key) }
    }
    /// Padding around the content.
    pub fn pad(mut self, p: f32) -> Self {
        self.pad = p;
        self
    }
    /// Gap between rows of the content.
    pub fn gap(mut self, g: f32) -> Self {
        self.gap = g;
        self
    }
    pub fn show<R>(self, ui: &mut Ui, r: Rect, f: impl FnOnce(&mut Ui) -> R) -> R {
        let id = ui.make_id(self.key);
        ui.push_scope(self.key);
        let (x, y) = ui.scroll_begin(id, r, None, self.axes);
        ui.draw.push_scroll_clip(r);
        let wide = if self.axes.0 { ui.state::<ScrollState>(id).cw.max(r.w as f64) as f32 } else { r.w };
        let area = rect(r.x - x as f32 + self.pad, r.y - y as f32 + self.pad, wide - 2.0 * self.pad, 1e6);
        let gap = self.gap;
        let (out, used) = ui.column(area, |ui| {
            ui.gap(gap);
            f(ui)
        });
        ui.draw.pop_clip();
        let size = ((used.x - area.x + 2.0 * self.pad) as f64, (used.y - area.y + 2.0 * self.pad) as f64);
        ui.scroll_end(id, r, Some(size), self.axes);
        ui.pop_scope();
        ui.node(id, self.key, r, Role::Scroll, "", |_| {});
        out
    }
}
/// Rows of equal height; only visible ones are built.
pub struct VirtualList<'a> {
    key: &'a str,
    count: usize,
    row_h: f32,
    pad: f32,
    reveal: Option<usize>,
    width: f32,
}
impl<'a> VirtualList<'a> {
    pub fn new(key: &'a str, count: usize, row_h: f32) -> Self {
        VirtualList { key, count, row_h, pad: 0.0, reveal: None, width: 0.0 }
    }
    /// Space above the first and below the last row.
    pub fn pad(mut self, p: f32) -> Self {
        self.pad = p;
        self
    }
    /// Scroll until this row is visible.
    pub fn reveal(mut self, i: Option<usize>) -> Self {
        self.reveal = i;
        self
    }
    /// Content width: scrolls horizontally when wider than the view.
    pub fn width(mut self, w: f32) -> Self {
        self.width = w;
        self
    }
    /// `f(ui, index, rect)` for every visible row, each in its own scope. Returns the area's id (for `scroll_state`).
    pub fn show(self, ui: &mut Ui, r: Rect, mut f: impl FnMut(&mut Ui, usize, Rect)) -> Id {
        let id = ui.make_id(self.key);
        ui.push_scope(self.key);
        let axes = (self.width > r.w + 0.5, true);
        let content = (self.width.max(r.w) as f64, self.count as f64 * self.row_h as f64 + 2.0 * self.pad as f64);
        let (_, y) = ui.scroll_begin(id, r, Some(content), axes);
        ui.draw.push_scroll_clip(r);
        let (mut first, mut last) = visible_rows(y - self.pad as f64, r.h, self.row_h, self.count);
        if ui.walks() {
            // what the keyboard may come to next
            let n = (r.h / self.row_h.max(1.0)).ceil() as usize;
            (first, last) = (first.saturating_sub(n), (last + n).min(self.count));
        }
        for i in first..last {
            let ry = r.y + (i as f64 * self.row_h as f64 + self.pad as f64 - y) as f32;
            ui.push_scope(i);
            f(ui, i, rect(r.x, ry, r.w, self.row_h));
            ui.pop_scope();
        }
        ui.draw.pop_clip();
        if let Some(i) = ui.brought_row().filter(|i| *i < self.count).or(self.reveal) {
            let ry = r.y + (i as f64 * self.row_h as f64 + self.pad as f64 - y) as f32;
            ui.reveal(rect(r.x, ry, 1.0, self.row_h));
        }
        ui.scroll_end(id, r, None, axes);
        ui.pop_scope();
        id
    }
}
/// Index range of rows intersecting a view.
pub fn visible_rows(scroll: f64, view: f32, row_h: f32, count: usize) -> (usize, usize) {
    let h = row_h.max(1.0) as f64;
    let first = (scroll / h).floor().max(0.0) as usize;
    let last = ((scroll + view as f64) / h).ceil().max(0.0) as usize;
    (first.min(count), last.min(count))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn row_window() {
        assert_eq!(visible_rows(0.0, 100.0, 20.0, 1000), (0, 5));
        assert_eq!(visible_rows(10.0, 100.0, 20.0, 1000), (0, 6));
        assert_eq!(visible_rows(19_990.0, 100.0, 20.0, 1000), (999, 1000));
        assert_eq!(visible_rows(0.0, 100.0, 20.0, 0), (0, 0));
        // 100k rows: exact far down.
        assert_eq!(visible_rows(2_399_976.0, 24.0, 24.0, 100_000), (99_999, 100_000));
    }
}
