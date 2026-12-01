//! Layout: pure rect helpers (tracks, grids, alignment) and the flow regions behind `ui.row` / `ui.column`.
use pn_base::{Rect, Vec2, rect};

/// Size of a track along the layout axis.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Track {
    /// Fixed points.
    Px(f32),
    /// Share of the remaining space.
    Fr(f32),
    /// Share of the remaining space with limits.
    Flex { fr: f32, min: f32, max: f32 },
}
pub use Track::*;

/// Positions and sizes of tracks in `total` points with `gap` between them, whole points where possible.
pub fn tracks(total: f32, gap: f32, t: &[Track]) -> Vec<(f32, f32)> {
    let n = t.len();
    if n == 0 {
        return vec![];
    }
    let mut size = vec![0f32; n];
    let mut fixed = gap * (n - 1) as f32;
    let mut open: Vec<usize> = vec![];
    for (i, x) in t.iter().enumerate() {
        match x {
            Px(p) => {
                size[i] = *p;
                fixed += p;
            }
            _ => open.push(i),
        }
    }
    let mut left = (total - fixed).max(0.0);
    // Resolve min/max violations first, then share the rest.
    loop {
        let sum: f32 = open.iter().map(|i| fr(&t[*i])).sum();
        if sum <= 0.0 {
            break;
        }
        let bad = open.iter().position(|i| match t[*i] {
            Flex { fr, min, max } => {
                let w = left * fr / sum;
                w < min || w > max
            }
            _ => false,
        });
        match bad {
            Some(k) => {
                let i = open.remove(k);
                let Flex { fr, min, max } = t[i] else { break };
                size[i] = (left * fr / sum).clamp(min, max.max(min));
                left = (left - size[i]).max(0.0);
            }
            None => {
                let (mut acc, mut given) = (0.0, 0.0);
                for i in &open {
                    acc += fr(&t[*i]);
                    let edge = (left * acc / sum).round();
                    size[*i] = edge - given;
                    given = edge;
                }
                break;
            }
        }
    }
    let mut x = 0.0;
    size.into_iter()
        .map(|w| {
            let o = (x, w);
            x += w + gap;
            o
        })
        .collect()
}
fn fr(t: &Track) -> f32 {
    match t {
        Px(_) => 0.0,
        Fr(f) | Flex { fr: f, .. } => *f,
    }
}

/// Rect helpers on top of the cutters in pn-base.
pub trait RectExt {
    /// Split into columns.
    fn cols(&self, gap: f32, t: &[Track]) -> Vec<Rect>;
    /// Split into rows.
    fn rows(&self, gap: f32, t: &[Track]) -> Vec<Rect>;
    /// n equal columns.
    fn cols_n(&self, n: usize, gap: f32) -> Vec<Rect>;
    fn rows_n(&self, n: usize, gap: f32) -> Vec<Rect>;
    /// Place a box; 0 = left/top, 0.5 = center, 1 = right/bottom.
    fn align(&self, w: f32, h: f32, ax: f32, ay: f32) -> Rect;
    fn centered(&self, w: f32, h: f32) -> Rect;
    fn pad(&self, l: f32, t: f32, r: f32, b: f32) -> Rect;
    /// Strip at an edge without removing it.
    fn top_strip(&self, h: f32) -> Rect;
    fn bottom_strip(&self, h: f32) -> Rect;
    fn left_strip(&self, w: f32) -> Rect;
    fn right_strip(&self, w: f32) -> Rect;
    /// Full width row of height h, vertically centered.
    fn mid_strip(&self, h: f32) -> Rect;
    fn pos(&self) -> Vec2;
    fn union(&self, o: &Rect) -> Rect;
    fn from_points(a: Vec2, b: Vec2) -> Rect;
    /// Move inside `outer` (shrinks when larger).
    fn clamp_into(&self, outer: &Rect) -> Rect;
}
impl RectExt for Rect {
    fn cols(&self, gap: f32, t: &[Track]) -> Vec<Rect> {
        tracks(self.w, gap, t).into_iter().map(|(x, w)| rect(self.x + x, self.y, w, self.h)).collect()
    }
    fn rows(&self, gap: f32, t: &[Track]) -> Vec<Rect> {
        tracks(self.h, gap, t).into_iter().map(|(y, h)| rect(self.x, self.y + y, self.w, h)).collect()
    }
    fn cols_n(&self, n: usize, gap: f32) -> Vec<Rect> {
        self.cols(gap, &vec![Fr(1.0); n])
    }
    fn rows_n(&self, n: usize, gap: f32) -> Vec<Rect> {
        self.rows(gap, &vec![Fr(1.0); n])
    }
    fn align(&self, w: f32, h: f32, ax: f32, ay: f32) -> Rect {
        rect(self.x + (self.w - w) * ax, self.y + (self.h - h) * ay, w, h)
    }
    fn centered(&self, w: f32, h: f32) -> Rect {
        self.align(w, h, 0.5, 0.5)
    }
    fn pad(&self, l: f32, t: f32, r: f32, b: f32) -> Rect {
        rect(self.x + l, self.y + t, (self.w - l - r).max(0.0), (self.h - t - b).max(0.0))
    }
    fn top_strip(&self, h: f32) -> Rect {
        rect(self.x, self.y, self.w, h)
    }
    fn bottom_strip(&self, h: f32) -> Rect {
        rect(self.x, self.b() - h, self.w, h)
    }
    fn left_strip(&self, w: f32) -> Rect {
        rect(self.x, self.y, w, self.h)
    }
    fn right_strip(&self, w: f32) -> Rect {
        rect(self.r() - w, self.y, w, self.h)
    }
    fn mid_strip(&self, h: f32) -> Rect {
        rect(self.x, self.y + (self.h - h) * 0.5, self.w, h)
    }
    fn pos(&self) -> Vec2 {
        pn_base::vec2(self.x, self.y)
    }
    fn union(&self, o: &Rect) -> Rect {
        let (x, y) = (self.x.min(o.x), self.y.min(o.y));
        rect(x, y, self.r().max(o.r()) - x, self.b().max(o.b()) - y)
    }
    fn from_points(a: Vec2, b: Vec2) -> Rect {
        rect(a.x.min(b.x), a.y.min(b.y), (a.x - b.x).abs(), (a.y - b.y).abs())
    }
    fn clamp_into(&self, o: &Rect) -> Rect {
        let (w, h) = (self.w.min(o.w), self.h.min(o.h));
        rect(self.x.clamp(o.x, o.r() - w), self.y.clamp(o.y, o.b() - h), w, h)
    }
}

/// Where a widget goes.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub enum Place {
    /// Natural width in the current flow.
    #[default]
    Auto,
    /// All remaining width in the current flow.
    Fill,
    /// Fixed width in the current flow.
    W(f32),
    /// Explicit rect.
    At(Rect),
}
#[derive(Copy, Clone, Debug, PartialEq)]
pub(crate) enum Dir {
    Col,
    Row,
    RowRev,
}
/// Flow cursor.
#[derive(Copy, Clone, Debug)]
pub(crate) struct Region {
    pub area: Rect,
    pub x: f32,
    pub y: f32,
    pub dir: Dir,
    pub gap: f32,
    /// Extent of everything allocated so far (right, bottom).
    pub used: (f32, f32),
    pub count: u32,
}
impl Region {
    pub fn new(area: Rect, dir: Dir, gap: f32) -> Region {
        Region { area, x: if dir == Dir::RowRev { area.r() } else { area.x }, y: area.y, dir, gap, used: (area.x, area.y), count: 0 }
    }
    /// Space not yet allocated.
    pub fn remaining(&self) -> Rect {
        match self.dir {
            Dir::Col => rect(self.area.x, self.y, self.area.w, (self.area.b() - self.y).max(0.0)),
            Dir::Row => rect(self.x, self.area.y, (self.area.r() - self.x).max(0.0), self.area.h),
            Dir::RowRev => rect(self.area.x, self.area.y, (self.x - self.area.x).max(0.0), self.area.h),
        }
    }
    pub fn alloc(&mut self, w: f32, h: f32) -> Rect {
        self.count += 1;
        let r = match self.dir {
            Dir::Col => {
                let r = rect(self.area.x, self.y, w, h);
                self.y += h + self.gap;
                r
            }
            Dir::Row => {
                let r = rect(self.x, self.area.y + ((self.area.h - h) * 0.5).round(), w, h);
                self.x += w + self.gap;
                r
            }
            Dir::RowRev => {
                let r = rect(self.x - w, self.area.y + ((self.area.h - h) * 0.5).round(), w, h);
                self.x -= w + self.gap;
                r
            }
        };
        self.used = (self.used.0.max(r.r()), self.used.1.max(r.b()));
        r
    }
    pub fn space(&mut self, d: f32) {
        match self.dir {
            Dir::Col => {
                self.y += d;
                self.used.1 = self.used.1.max(self.y);
            }
            Dir::Row => self.x += d,
            Dir::RowRev => self.x -= d,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tracks_share_space() {
        let t = tracks(300.0, 10.0, &[Px(50.0), Fr(1.0), Fr(2.0)]);
        assert_eq!(t, [(0.0, 50.0), (60.0, 77.0), (147.0, 153.0)]);
        assert_eq!(t[2].0 + t[2].1, 300.0);
        let t = tracks(100.0, 0.0, &[Flex { fr: 1.0, min: 80.0, max: 999.0 }, Fr(1.0)]);
        assert_eq!(t, [(0.0, 80.0), (80.0, 20.0)]);
        let t = tracks(100.0, 0.0, &[Flex { fr: 1.0, min: 0.0, max: 10.0 }, Fr(1.0)]);
        assert_eq!(t[1], (10.0, 90.0));
        assert_eq!(tracks(10.0, 5.0, &[Px(50.0), Fr(1.0)])[1].1, 0.0);
        // Rounded edges never lose or overlap a point.
        for n in 1..9 {
            let t = tracks(101.0, 0.0, &vec![Fr(1.0); n]);
            assert!(t.windows(2).all(|w| w[0].0 + w[0].1 == w[1].0));
            assert_eq!(t[n - 1].0 + t[n - 1].1, 101.0);
        }
    }
    #[test]
    fn regions_flow() {
        let mut r = Region::new(rect(10.0, 10.0, 100.0, 50.0), Dir::Row, 4.0);
        assert_eq!(r.alloc(20.0, 20.0), rect(10.0, 25.0, 20.0, 20.0));
        assert_eq!(r.alloc(20.0, 50.0), rect(34.0, 10.0, 20.0, 50.0));
        assert_eq!(r.remaining().w, 52.0);
        let mut r = Region::new(rect(0.0, 0.0, 100.0, 20.0), Dir::RowRev, 4.0);
        assert_eq!(r.alloc(20.0, 20.0).x, 80.0);
        assert_eq!(r.remaining().w, 76.0);
        let mut c = Region::new(rect(0.0, 0.0, 100.0, 100.0), Dir::Col, 2.0);
        c.alloc(100.0, 10.0);
        assert_eq!(c.alloc(50.0, 10.0).y, 12.0);
        assert_eq!(c.used, (100.0, 22.0));
    }
    #[test]
    fn rect_helpers() {
        let r = rect(0.0, 0.0, 100.0, 40.0);
        assert_eq!(r.centered(20.0, 20.0), rect(40.0, 10.0, 20.0, 20.0));
        assert_eq!(rect(90.0, 35.0, 30.0, 10.0).clamp_into(&r), rect(70.0, 30.0, 30.0, 10.0));
        assert_eq!(r.cols_n(4, 4.0)[3], rect(78.0, 0.0, 22.0, 40.0));
    }
}
