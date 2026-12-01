//! Lines, curves and round shapes.
use super::*;

impl Painter {
    fn seg(
        &mut self,
        p0: Vec2,
        p1: Vec2,
        prev: Option<Vec2>,
        next: Option<Vec2>,
        hw: f32,
        c0: Color,
        c1: Color,
        flags: u32,
        dash: [f32; 3],
    ) {
        let e = hw + 1.5;
        let pv = prev.unwrap_or(p0);
        let nx = next.unwrap_or(p1);
        let i = Inst {
            rect: [p0.x.min(p1.x) - e, p0.y.min(p1.y) - e, p0.x.max(p1.x) + e, p0.y.max(p1.y) + e],
            a: [p0.x, p0.y, p1.x, p1.y],
            b: [pv.x, pv.y, nx.x, nx.y],
            aux: [hw, dash[0], dash[1], dash[2]],
            c0: self.col(c0),
            c1: self.col(c1),
            kind: k::SEG | flags | (prev.is_some() as u32) << 10 | (next.is_some() as u32) << 11,
            ..Z
        };
        self.push(i);
    }
    /// Straight line with round caps (not snapped).
    pub fn line(&mut self, a: Vec2, b: Vec2, w: f32, c: Color) {
        let s = self.scale;
        self.seg(a * s, b * s, None, None, w * s * 0.5, c, c, 0, [0.0; 3]);
    }
    /// Straight line with flat caps.
    pub fn line_butt(&mut self, a: Vec2, b: Vec2, w: f32, c: Color) {
        let s = self.scale;
        self.seg(a * s, b * s, None, None, w * s * 0.5, c, c, 3 << 8, [0.0; 3]);
    }
    /// Dashed line; `phase` shifts the pattern (points).
    pub fn dashed(&mut self, a: Vec2, b: Vec2, w: f32, c: Color, on: f32, off: f32, phase: f32) {
        let s = self.scale;
        self.seg(a * s, b * s, None, None, w * s * 0.5, c, c, 3 << 8 | 1 << 12, [phase * s, on * s, off * s]);
    }
    pub fn dashed_rect(&mut self, r: Rect, w: f32, c: Color, on: f32, off: f32, phase: f32) {
        let r = self.snap_rect(r).inset(w * 0.5);
        let (p0, p1, p2, p3) = (vec2(r.x, r.y), vec2(r.r(), r.y), vec2(r.r(), r.b()), vec2(r.x, r.b()));
        self.dashed(p0, p1, w, c, on, off, phase);
        self.dashed(p1, p2, w, c, on, off, phase + r.w);
        self.dashed(p2, p3, w, c, on, off, phase + r.w + r.h);
        self.dashed(p3, p0, w, c, on, off, phase + 2.0 * r.w + r.h);
    }
    /// Polyline with round joins and caps; translucent colors never double-blend at the joints.
    pub fn polyline(&mut self, pts: &[Vec2], w: f32, c: Color, closed: bool) {
        self.polyline_ex(pts, w, &|_| c, closed, None)
    }
    /// Polyline with a color per point index and an optional dash (on, off, phase).
    pub fn polyline_ex(&mut self, pts: &[Vec2], w: f32, color: &dyn Fn(usize) -> Color, closed: bool, dash: Option<(f32, f32, f32)>) {
        if !self.enabled {
            return;
        }
        let s = self.scale;
        let mut q = std::mem::take(&mut self.tmp);
        q.clear();
        let mut idx: Vec<usize> = Vec::with_capacity(pts.len());
        for (n, p) in pts.iter().enumerate() {
            let p = *p * s;
            if q.last().is_none_or(|l: &Vec2| l.dist(p) > 0.02) {
                q.push(p);
                idx.push(n);
            }
        }
        if closed && q.len() > 2 && q[0].dist(q[q.len() - 1]) <= 0.02 {
            q.pop();
            idx.pop();
        }
        let n = q.len();
        if n == 1 {
            let c = color(idx[0]);
            self.seg(q[0], q[0], None, None, w * s * 0.5, c, c, 0, [0.0; 3]);
        }
        let closed = closed && n > 2;
        let mut run = dash.map_or(0.0, |d| d.2 * s);
        for k in 0..if closed { n } else { n.saturating_sub(1) } {
            let (a, b) = (q[k], q[(k + 1) % n]);
            let prev = if closed { Some(q[(k + n - 1) % n]) } else { (k > 0).then(|| q[k - 1]) };
            let next = if closed { Some(q[(k + 2) % n]) } else { (k + 2 < n).then(|| q[k + 2]) };
            let d = dash.map_or([0.0; 3], |d| [run, d.0 * s, d.1 * s]);
            self.seg(a, b, prev, next, w * s * 0.5, color(idx[k]), color(idx[(k + 1) % n]), (dash.is_some() as u32) << 12, d);
            run += a.dist(b);
        }
        self.tmp = q;
    }
    // ---------------------------------------------------------------- round things
    pub fn circle(&mut self, c: Vec2, r: f32, fill: impl Into<Fill>) {
        self.boxed_free(rect(c.x - r, c.y - r, r * 2.0, r * 2.0), &BoxStyle::new(fill).radius(r))
    }
    pub fn circle_bordered(&mut self, c: Vec2, r: f32, fill: impl Into<Fill>, w: f32, border: Color) {
        self.boxed_free(rect(c.x - r, c.y - r, r * 2.0, r * 2.0), &BoxStyle::new(fill).radius(r).border(w, border))
    }
    /// Circle outline centered on radius `r`.
    pub fn ring(&mut self, c: Vec2, r: f32, w: f32, color: Color) {
        let s = self.scale;
        let (cx, cy, e) = (c.x * s, c.y * s, r * s + w * s * 0.5 + 1.0);
        let i = Inst {
            rect: [cx - e, cy - e, cx + e, cy + e],
            a: [cx, cy, r * s, w * s * 0.5],
            c0: self.col(color),
            c1: self.col(color),
            kind: k::ARC | 1 << 12,
            ..Z
        };
        self.push(i);
    }
    /// Arc from angle `a0` to `a1` (radians, 0 = +x, clockwise on screen), colors blended along it.
    pub fn arc(&mut self, c: Vec2, r: f32, w: f32, a0: f32, a1: f32, c0: Color, c1: Color, butt: bool) {
        let s = self.scale;
        let (cx, cy, e) = (c.x * s, c.y * s, r * s + w * s * 0.5 + 1.0);
        let span = (a1 - a0).abs();
        if span < 1e-5 {
            return;
        }
        let (a0, a1, c0, c1) = if a1 < a0 { (a1, a0, c1, c0) } else { (a0, a1, c0, c1) };
        let mid = (a0 + a1) * 0.5;
        let half = (span * 0.5).min(std::f32::consts::PI);
        let full = span >= std::f32::consts::TAU - 1e-4;
        let grad = c0 != c1;
        let margin = (std::f32::consts::TAU - span) * 0.5;
        let i = Inst {
            rect: [cx - e, cy - e, cx + e, cy + e],
            a: [cx, cy, r * s, w * s * 0.5],
            b: [mid.cos(), mid.sin(), half.sin(), half.cos()],
            aux: [a0, span, margin, 0.0],
            c0: self.col(c0),
            c1: self.col(c1),
            kind: k::ARC | (full as u32) << 12 | (butt as u32) << 9 | (grad as u32) << 8,
            ..Z
        };
        self.push(i);
    }
    /// Filled polygon (any simple shape) with an optional border centered on the outline.
    pub fn poly(&mut self, pts: &[Vec2], fill: impl Into<Fill>, border: Option<(f32, Color)>) {
        if pts.len() < 3 || !self.enabled {
            return;
        }
        let s = self.scale;
        let first = self.points.len();
        let (mut lo, mut hi) = (vec2(f32::MAX, f32::MAX), vec2(f32::MIN, f32::MIN));
        for p in pts {
            let q = *p * s;
            lo = vec2(lo.x.min(q.x), lo.y.min(q.y));
            hi = vec2(hi.x.max(q.x), hi.y.max(q.y));
            self.points.push([q.x, q.y]);
        }
        let bw = border.map_or(0.0, |b| b.0 * s * 0.5);
        let e = bw + 1.0;
        let mut i = Inst {
            rect: [lo.x - e, lo.y - e, hi.x + e, hi.y + e],
            a: [(lo.x + hi.x) * 0.5, (lo.y + hi.y) * 0.5, 0.0, 0.0],
            b: [hi.x - lo.x, hi.y - lo.y, 0.0, 0.0],
            aux: [first as f32, pts.len() as f32, bw, 0.0],
            kind: k::POLY,
            ..Z
        };
        self.paint(&mut i, fill.into());
        if let Some((_, c)) = border {
            i.c2 = self.col(c);
        }
        self.push(i);
    }
    /// The slit: vertical vesica of the identity (1.4), centered. Swap w and h for a horizontal one with `horizontal`.
    pub fn slit(&mut self, c: Vec2, w: f32, h: f32, fill: impl Into<Fill>, border: Option<(f32, Color)>) {
        self.slit_dir(c, w, h, false, fill, border)
    }
    pub fn slit_dir(&mut self, c: Vec2, w: f32, h: f32, horizontal: bool, fill: impl Into<Fill>, border: Option<(f32, Color)>) {
        const N: usize = 10;
        let mut p = [vec2(0.0, 0.0); 2 * N];
        for i in 0..N {
            let t = i as f32 / N as f32;
            let b = bezier_at([vec2(0.0, -0.5 * h), vec2(0.667 * w, -0.22 * h), vec2(0.667 * w, 0.22 * h), vec2(0.0, 0.5 * h)], t);
            p[i] = b;
            p[N + i] = vec2(-b.x, -b.y);
        }
        for q in &mut p {
            *q = if horizontal { vec2(c.x + q.y, c.y + q.x) } else { vec2(c.x + q.x, c.y + q.y) };
        }
        self.poly(&p, fill, border);
    }
    pub fn triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, fill: impl Into<Fill>) {
        self.poly(&[a, b, c], fill, None)
    }
    /// Area between two functions sampled at uniform x steps: `pts[i]` = (top y, bottom y) at `x0 + i * step`. Constant cost per pixel.
    pub fn area(&mut self, x0: f32, step: f32, pts: &[(f32, f32)], fill: impl Into<Fill>) {
        if pts.len() < 2 || !self.enabled {
            return;
        }
        let s = self.scale;
        let first = self.points.len();
        let (mut lo, mut hi) = (f32::MAX, f32::MIN);
        for p in pts {
            lo = lo.min(p.0 * s);
            hi = hi.max(p.1 * s);
            self.points.push([p.0 * s, p.1 * s]);
        }
        let x1 = x0 + step * (pts.len() - 1) as f32;
        let mut i = Inst {
            rect: [(x0 * s - 1.0).floor(), (lo - 1.0).floor(), (x1 * s + 1.0).ceil(), (hi + 1.0).ceil()],
            aux: [first as f32, pts.len() as f32, x0 * s, step * s],
            kind: k::AREA,
            ..Z
        };
        self.paint(&mut i, fill.into());
        i.a[0] = lo;
        i.a[1] = hi;
        self.push(i);
    }
}
