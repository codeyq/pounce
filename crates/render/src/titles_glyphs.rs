//! The parts of a title as instances: where every glyph, rule and field is in a frame, how visible, in which colour.
use super::anim::{self, Anim, Phase, Unit, Who, Xf};
use super::layout::{Char, Line, TextLayout};
use super::raster::{BORDER, Cell, Raster, Slot, reduction_origin};
use super::words::Words;
use super::{Encoding, NOTHING, Placed, Style, union};
use crate::*;

#[repr(C)]
#[derive(Copy, Clone, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(super) struct GlyphI {
    o: [f32; 4],
    ax: [f32; 4],
    uv: [f32; 4],
    cell: [f32; 4],
    pub p: [f32; 4],
    foot: [f32; 4],
    wipe: [f32; 4],
    clip: [f32; 4],
    paint: [f32; 4],
    spaint: [f32; 4],
    grad: [f32; 4],
}
impl GlyphI {
    /// What it covers of the frame.
    pub fn bounds(&self) -> [f32; 4] {
        bounds([self.o[0], self.o[1]], [self.ax[0], self.ax[1]], [self.ax[2], self.ax[3]])
    }
}
const FAR: f32 = 1e6;
pub(super) const ALL: [f32; 4] = [-FAR, -FAR, FAR, FAR];
/// Modes of `title_glyph`.
const NO_STROKE: f32 = 1.0;
const LATER: f32 = 2.0;
const OWN_FILL: f32 = 4.0;
const OWN_STROKE: f32 = 8.0;
const RECT: f32 = 16.0;
/// In the place of the share of a halo: what is added to what is there.
const ADDED: f32 = 2.0;
/// Pixels from its place from which on a letter is drawn from the masks for that place too.
const NEAR: f32 = 0.5;

/// x' = a x + c y + e, y' = b x + d y + f.
#[derive(Copy, Clone, Debug, PartialEq)]
pub(super) struct Aff(pub [f32; 6]);
impl Aff {
    const ID: Aff = Aff([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
    pub fn at(&self, p: [f32; 2]) -> [f32; 2] {
        let m = &self.0;
        [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]
    }
    fn dir(&self, p: [f32; 2]) -> [f32; 2] {
        let m = &self.0;
        [m[0] * p[0] + m[2] * p[1], m[1] * p[0] + m[3] * p[1]]
    }
    /// First `o`, then this.
    pub fn after(&self, o: &Aff) -> Aff {
        let (x, y) = (self.dir([o.0[0], o.0[1]]), self.dir([o.0[2], o.0[3]]));
        let t = self.at([o.0[4], o.0[5]]);
        Aff([x[0], x[1], y[0], y[1], t[0], t[1]])
    }
    /// Scale and turn about a point, then move.
    pub fn about(p: [f32; 2], sx: f32, sy: f32, rot: f32, mv: [f32; 2]) -> Aff {
        if rot == 0.0 && sx == 1.0 && sy == 1.0 {
            return Aff([1.0, 0.0, 0.0, 1.0, mv[0], mv[1]]);
        }
        let (s, c) = rot.sin_cos();
        let m = [c * sx, s * sx, -s * sy, c * sy];
        Aff([m[0], m[1], m[2], m[3], p[0] - m[0] * p[0] - m[2] * p[1] + mv[0], p[1] - m[1] * p[0] - m[3] * p[1] + mv[1]])
    }
    fn inverse(&self) -> Option<[f32; 4]> {
        let m = &self.0;
        let d = m[0] * m[3] - m[1] * m[2];
        (d.abs() > 1e-6).then(|| [m[3] / d, -m[1] / d, -m[2] / d, m[0] / d])
    }
}
/// What happens to a part: where it is moved to, and the rest.
#[derive(Copy, Clone, Debug)]
pub(super) struct Move {
    pub m: Aff,
    pub alpha: f32,
    pub blur: f32,
    /// Visible range from, to, softness, axis (1 x, 2 y); px of the frame.
    pub wipe: Option<[f32; 4]>,
    /// Outside of it nothing is drawn.
    pub clip: [f32; 4],
    pub swap: u32,
}
impl Move {
    const NONE: Move = Move { m: Aff::ID, alpha: 1.0, blur: 0.0, wipe: None, clip: ALL, swap: 0 };
    fn hidden(&self) -> bool {
        self.alpha <= 0.0
    }
}
/// How much of a letter comes from the masks for its place: all when it is there, nothing when it is further off than half a pixel.
fn near(k: &Move, c: &Cell, at: [f32; 2], em: f32) -> f32 {
    if k.m == Aff::ID && k.blur == 0.0 {
        return 1.0;
    }
    let (x, y) = (at[0] + c.left, at[1] + c.top);
    let corners = [[x, y], [x + c.w as f32, y], [x, y + c.h as f32], [x + c.w as f32, y + c.h as f32]];
    let off = |p: &[f32; 2]| {
        let q = k.m.at(*p);
        (q[0] - p[0]).hypot(q[1] - p[1])
    };
    let far = if k.m == Aff::ID { 0.0 } else { corners.iter().map(off).fold(0.0, f32::max) };
    let w = (1.0 - (far + 2.0 * k.blur * em) / NEAR).clamp(0.0, 1.0);
    w * w * (3.0 - 2.0 * w)
}
/// Everything that is drawn of a title's letters in one frame.
pub(super) struct Drawn {
    pub masks: Vec<Vec<GlyphI>>,
    pub colors: Vec<Vec<GlyphI>>,
    /// Letters of the words that are lit.
    pub lit: Vec<Vec<GlyphI>>,
    /// The same from the masks for exactly their place.
    pub still: Vec<Vec<GlyphI>>,
    pub still_colors: Vec<Vec<GlyphI>>,
    pub still_lit: Vec<Vec<GlyphI>>,
    /// Underlines, the cursor.
    pub rules: Vec<GlyphI>,
    /// Fields behind lines and characters.
    pub under: Vec<GlyphI>,
    pub bounds: [f32; 4],
}
/// Where a title is in its life.
#[derive(Copy, Clone, Debug)]
pub(super) struct Moment {
    pub phase: Phase,
    pub tau: f64,
    pub dur: f64,
    /// Seconds since the entrance ended and until the exit begins.
    pub stands: [f64; 2],
}
/// What instances are made of.
pub(super) struct Scene<'a> {
    pub st: &'a Style,
    pub lay: &'a TextLayout,
    pub pl: &'a Placed,
    pub params: &'a ParamSet,
    pub t: Time,
    pub now: Moment,
    pub words: Option<&'a Words>,
    pub enc: &'a Encoding,
    pub w: u32,
    pub h: u32,
    pub margin: f32,
    /// What the letters stand on.
    pub path: Option<&'a super::path::Along>,
    /// Boxes of lines: state of the background.
    pub deco: anim::Decor,
}
/// Values of the letters one by one at a moment.
#[derive(Copy, Clone)]
pub(super) struct Letter {
    offset: [f32; 2],
    scale: [f32; 2],
    rot: f32,
    alpha: f32,
    blur: f32,
    /// In space: turned up and to the right, farther away (ems).
    pub turn: [f32; 2],
    pub away: f32,
}

impl Scene<'_> {
    /// Units of a title: how many, and which one a character belongs to.
    pub(super) fn who(&self, u: Unit, ch: &Char, c: f32) -> Who {
        let (i, n) = match u {
            Unit::Block => (0, 1),
            Unit::Line => (ch.line, self.lay.lines.len() as u32),
            Unit::Word => (ch.word, self.lay.words.len() as u32),
            Unit::Char => (ch.order, self.lay.visible),
        };
        Who { i, n, c, line: ch.line }
    }
    /// Middle of a unit in pixels.
    pub(super) fn middle(&self, u: Unit, ch: &Char, ln: &Line) -> [f32; 2] {
        let (lay, pl) = (self.lay, self.pl);
        let (a, b) = match u {
            Unit::Block => return [pl.ox + pl.tw * 0.5, pl.oy + pl.th * 0.5],
            Unit::Line => (ln.x0, ln.x1),
            Unit::Word => (lay.words[ch.word as usize].x0, lay.words[ch.word as usize].x1),
            Unit::Char => (ch.x0, ch.x1),
        };
        let (x, y) = (pl.along(lay, (a + b) * 0.5), pl.middle(lay, ln));
        if lay.vertical { [y, x] } else { [x, y] }
    }
    fn affine(&self, x: &Xf, u: Unit, ch: &Char, ln: &Line, em: f32) -> Aff {
        let (lay, pl) = (self.lay, self.pl);
        let mut mv = [x.dx * em, x.dy * em];
        if lay.vertical && !x.screen {
            mv = [-mv[1], mv[0]]
        }
        if x.track != 0.0 {
            let frac = [0.0, 0.5, 1.0, 0.0][self.st.spec.align.min(3) as usize];
            let anchor = ln.x0 + (ln.x1 - ln.x0) * frac;
            let d = ((ch.x0 + ch.x1) * 0.5 - anchor) * pl.kk * x.track;
            mv[lay.vertical as usize] += d;
        }
        let mut p = self.middle(u, ch, ln);
        if x.pivot != 0.0 {
            if lay.vertical { p[0] += x.pivot * em } else { p[1] -= x.pivot * em }
        }
        let (sx, sy) = if lay.vertical && !x.screen { (x.sy, x.sx) } else { (x.sx, x.sy) };
        Aff::about(p, sx, sy, x.rot, mv)
    }
    fn wipe(&self, x: &Xf, ln: &Line, em: f32) -> Option<[f32; 4]> {
        if x.wipe == [0.0, 1.0] {
            return None;
        }
        let (lay, pl) = (self.lay, self.pl);
        let (a0, b0) = (x.wipe[0], x.wipe[1]);
        let (lo, hi, soft, ov, backwards) = if x.across {
            let (m, half) = (pl.middle(lay, ln), 0.6 * em);
            (m - half, m + half, 0.4 * em, 0.15 * em, false)
        } else {
            (pl.along(lay, ln.x0), pl.along(lay, ln.x1), 0.7 * em, 0.35 * em, ln.rtl)
        };
        // the axis across rows is y, along columns too
        let axis = if x.across != lay.vertical { 2.0 } else { 1.0 };
        Some(if backwards {
            [lerp(hi + ov, lo - ov - soft, b0), lerp(hi + ov + soft, lo - ov, a0), soft, axis]
        } else {
            [lerp(lo - ov - soft, hi + ov, a0), lerp(lo - ov, hi + ov + soft, b0), soft, axis]
        })
    }
    /// Values of the letters, one per unit; empty: there are none.
    pub(super) fn letters(&self, n: u32) -> Vec<Letter> {
        if !self.st.letters {
            return vec![];
        }
        let (s, p) = (schemas::title(), self.params);
        let get = |i: usize, t: Time| p.get(s, i, t);
        let delay = get(schemas::tt::UNIT_DELAY, self.t)[0] as f64;
        let on = get(schemas::tt::WRITE_ON, self.t);
        (0..n.max(1))
            .map(|i| {
                let turn = self.st.tune.order.turn(i, n) as f64 * (n.max(1) - 1) as f64;
                let t = if delay == 0.0 { self.t } else { self.t - Time::from_secs(delay * turn) };
                use schemas::tt::*;
                let (o, k) = (get(UNIT_OFFSET, t), get(UNIT_SCALE, t));
                let (a, b) = (on[0].min(on[1]) * n as f32, on[0].max(on[1]) * n as f32);
                let shown = (b - turn as f32).clamp(0.0, 1.0) * (turn as f32 + 1.0 - a).clamp(0.0, 1.0);
                Letter {
                    offset: [o[0], o[1]],
                    scale: [k[0], k[1]],
                    rot: get(UNIT_ROTATION, t)[0].to_radians(),
                    alpha: (get(UNIT_OPACITY, t)[0] / 100.0).clamp(0.0, 1.0) * shown,
                    blur: get(UNIT_BLUR, t)[0].max(0.0),
                    turn: [get(UNIT_TURN, t)[0], get(UNIT_TURN, t)[1]],
                    away: get(UNIT_AWAY, t)[0],
                }
            })
            .collect()
    }
    /// What happens to a character.
    pub(super) fn motion(&self, ch: &Char, ln: &Line, letters: &[Letter]) -> Move {
        let (st, lay, pl) = (self.st, self.lay, self.pl);
        let em = ln.size * pl.kk;
        let mut k = Move::NONE;
        let half = ((ln.x1 - ln.x0) * 0.5).max(1e-3);
        let c = (((ch.x0 + ch.x1) * 0.5 - (ln.x0 + ln.x1) * 0.5).abs() / half).min(1.0);
        if !letters.is_empty() {
            let u = st.tune.unit.unwrap_or(Unit::Char);
            let l = letters[(self.who(u, ch, c).i as usize).min(letters.len() - 1)];
            let mid = self.middle(u, ch, ln);
            k.m = Aff::about(mid, l.scale[0], l.scale[1], l.rot, [l.offset[0] * em, l.offset[1] * em]);
            (k.alpha, k.blur) = (l.alpha, l.blur)
        }
        let (a, p, out) = match self.now.phase {
            Phase::Hold => (Anim::None, 1.0, false),
            Phase::In(p) => (st.a_in, p, false),
            Phase::Out(p) => (st.a_out, p, true),
        };
        // the fade of the whole is applied to the finished title
        if a != Anim::None && !a.whole(st.tune.unit) {
            let u = st.tune.unit.unwrap_or(a.unit());
            let x = anim::at(a, p, out, self.who(u, ch, c), &st.tune);
            let em = if u == Unit::Block { lay.lines[0].size * pl.kk } else { em };
            if !x.still() {
                k.m = self.affine(&x, u, ch, ln, em).after(&k.m);
            }
            k.alpha *= x.alpha;
            k.blur = k.blur.hypot(x.blur);
            k.wipe = self.wipe(&x, ln, em);
            k.swap = x.swap;
            if x.wipe[1] <= 0.0 || x.wipe[0] >= 1.0 {
                k.alpha = 0.0
            }
            if x.mask {
                let (m, h) = (pl.middle(lay, ln), 0.72 * ln.size * pl.kk + st.reach() * pl.kk);
                k.clip = if lay.vertical { [m - h, -FAR, m + h, FAR] } else { [-FAR, m - h, FAR, m + h] };
            }
        }
        if st.hold != anim::Hold::None {
            let u = st.hold.unit();
            let x = anim::hold(st.hold, self.now.tau, self.now.dur, self.now.stands, self.who(u, ch, c), st.hold_period, st.hold_amount);
            if !x.still() {
                k.m = self.affine(&x, u, ch, ln, if u == Unit::Block { lay.lines[0].size * pl.kk } else { em }).after(&k.m);
            }
            k.alpha *= x.alpha;
        }
        k
    }
    /// What a gradient runs over.
    fn span(&self, ch: &Char, ln: &Line) -> [f32; 4] {
        let half = 0.44 * ln.size * self.pl.kk;
        let x = match self.st.fill.over {
            Unit::Block => return self.pl.letters(self.lay),
            Unit::Line => [ln.x0, ln.x1],
            Unit::Word => {
                let w = &self.lay.words[ch.word as usize];
                [w.x0, w.x1]
            }
            Unit::Char => [ch.x0, ch.x1],
        };
        self.pl.part(self.lay, ln, x, [-half, half])
    }
    pub fn instances(&self, ras: Option<&Raster>, still: Option<&Raster>) -> Drawn {
        let (st, lay, pl) = (self.st, self.lay, self.pl);
        let pages = |r: Option<&Raster>, color: bool| vec![vec![]; r.map_or(0, |r| if color { r.colors.len() } else { r.masks.len() })];
        let mut d = Drawn {
            masks: pages(ras, false),
            colors: pages(ras, true),
            lit: pages(ras, false),
            still: pages(still, false),
            still_colors: pages(still, true),
            still_lit: pages(still, false),
            rules: vec![],
            under: vec![],
            bounds: NOTHING,
        };
        let frame = [-self.margin, -self.margin, self.w as f32 + self.margin, self.h as f32 + self.margin];
        let unit = st.tune.unit.unwrap_or(Unit::Char);
        let count = match unit {
            Unit::Block => 1,
            Unit::Line => lay.lines.len() as u32,
            Unit::Word => lay.words.len() as u32,
            Unit::Char => lay.visible,
        };
        let letters = self.letters(count);
        let graded = st.fill.kind > 0 || st.fill.stroke;
        let whole = if graded { pl.letters(lay) } else { NOTHING };
        let paints: Vec<(Option<[f32; 4]>, Option<[f32; 4]>)> =
            st.spec.runs.looks.iter().map(|r| (r.color.map(|c| self.enc.swatch(c)), r.stroke_color.map(|c| self.enc.swatch(c)))).collect();
        let mut last: Option<(u32, Move)> = None;
        for (gi, g) in lay.glyphs.iter().enumerate() {
            let ch = &lay.chars[g.ch as usize];
            let ln = &lay.lines[ch.line as usize];
            let mut k = match &last {
                Some(l) if l.0 == g.ch => l.1,
                _ => {
                    let k = self.motion(ch, ln, &letters);
                    last = Some((g.ch, k));
                    k
                }
            };
            let look = self.words.map(|w| w.look(g.ch as usize, ch.line, ln.rtl));
            if let Some(l) = &look {
                k.alpha *= l.alpha;
                if l.scale != 1.0 {
                    let (x, y) = (pl.along(lay, l.pivot), pl.middle(lay, ln));
                    let p = if lay.vertical { [y, x] } else { [x, y] };
                    k.m = Aff::about(p, l.scale, l.scale, 0.0, [0.0; 2]).after(&k.m)
                }
            }
            if let Some(p) = self.path {
                // as a piece: from its place on the straight line to its place on the path
                let (x, y) = (pl.along(lay, (ch.x0 + ch.x1) * 0.5), pl.line_y(lay, ln.para, ln.baseline));
                let first = &lay.lines[0];
                let beside = y - pl.line_y(lay, first.para, first.baseline);
                let Some((q, turn)) = p.at(p.from + x - (pl.ox + pl.tw * st.anchor[0])) else { continue };
                let (s, c) = turn.sin_cos();
                k.m = Aff::about([x, y], 1.0, 1.0, turn, [q[0] - s * beside - x, q[1] + c * beside - y]).after(&k.m);
                (k.wipe, k.clip) = (None, ALL)
            }
            if k.hidden() {
                continue;
            }
            // a letter that stands still has masks for its place; one that all but stands is drawn from both, so that none is seen to give way
            let own = still.filter(|_| k.swap == 0).and_then(|r| r.exact.as_ref()?.get(gi).map(|(c, at)| (r, *c, *at)));
            // CoreText draws pictures of characters at whole pixels: they come from the others, which are placed exactly
            let own = own.filter(|(r, c, _)| r.cells.get(*c as usize).and_then(Option::as_ref).is_none_or(|c| c.color.is_none()));
            let near = own.map_or(0.0, |(r, c, at)| {
                r.cells.get(c as usize).and_then(Option::as_ref).map_or(0.0, |c| near(&k, c, at, ln.size * pl.kk))
            });
            let moving = match ras {
                Some(r) if near < 1.0 => {
                    let (cell, at) = match k.swap {
                        0 => (g.cell, pl.glyph(lay, g)),
                        s => self.other(s, ch, ln, g),
                    };
                    Some((r, cell, at))
                }
                _ => None,
            };
            // without the others (they are not made while nothing moves) the own ones stand for all
            let near = if own.is_some() && moving.is_none() { 1.0 } else { near };
            for (src, weight, exact) in [(moving, 1.0 - near, false), (own, near, true)] {
                let Some((r, cell, origin)) = src.filter(|_| weight > 0.0) else { continue };
                let full = k.alpha;
                let k = if exact {
                    Move { m: Aff::ID, blur: 0.0, alpha: k.alpha * weight, ..k }
                } else {
                    Move { alpha: k.alpha * weight, ..k }
                };
                let Some(cell) = r.cells.get(cell as usize).and_then(Option::as_ref) else { continue };
                let is_color = cell.color.is_some();
                let em = ln.size * pl.kk;
                let t2p = if exact { 1.0 } else { pl.kk / r.scale };
                // footprint of a pixel in the mask
                let Some(inv) = k.m.inverse() else { continue };
                let foot0 = inv.map(|v| v / t2p);
                let tpp0 = foot0[0].hypot(foot0[1]).max(foot0[2].hypot(foot0[3]));
                // blur: pick the reduction whose sigma is about a texel and take off what the reductions and bilinear taps blur already
                let sigma0 = k.blur * ln.size * r.scale;
                let small = (tpp0 / super::draw::TEXELS).log2().ceil().max(0.0) as usize;
                let soft = if sigma0 > 0.05 { (sigma0 / 0.9).log2().floor().max(0.0) as usize } else { 0 };
                let lv = small.max(soft).min(r.levels - 1);
                let lk = (1u32 << lv) as f32;
                let own = 0.25 * (1.0 - 1.0 / (lk * lk)) + 1.0 / 6.0;
                // the area of the pixel blurs too
                let area = tpp0 * tpp0 / 12.0;
                let sigma = if sigma0 > 0.05 { ((sigma0 * sigma0 + area) / (lk * lk) - own).max(0.0025).sqrt() } else { 0.0 };
                let halo = (sigma0 * 0.5 / tpp0.max(1e-3)).min(1.0);
                // pixels whose middle lies outside of the mask still see part of it; the mask itself has two empty texels around it
                let blurred = if sigma > 0.0 { 3.0 * sigma0 } else { 0.0 };
                let grow = if exact { 0.0 } else { blurred.max(0.5 * tpp0 + lk - 3.0).max(0.0) };
                let (u0, v0, u1, v1) = (-grow, -grow, cell.w as f32 + grow, cell.h as f32 + grow);
                let rest = [
                    origin[0] + (cell.left + u0) * t2p,
                    origin[1] + (cell.top + v0) * t2p,
                    origin[0] + (cell.left + u1) * t2p,
                    origin[1] + (cell.top + v1) * t2p,
                ];
                let (o, x, y) = (k.m.at([rest[0], rest[1]]), k.m.dir([rest[2] - rest[0], 0.0]), k.m.dir([0.0, rest[3] - rest[1]]));
                let dst = bounds(o, x, y);
                if dst[2] <= frame[0] || dst[3] <= frame[1] || dst[0] >= frame[2] || dst[1] >= frame[3] {
                    continue;
                }
                let (fill, stroke) = paints.get((ch.look as usize).wrapping_sub(1)).copied().unwrap_or((None, None));
                let grad = if graded {
                    let s = if st.fill.over == Unit::Block { whole } else { self.span(ch, ln) };
                    let f = |v: f32, a: f32, b: f32| (v - a) / (b - a).max(1e-3);
                    [f(rest[0], s[0], s[2]), f(rest[1], s[1], s[3]), f(rest[2], s[0], s[2]), f(rest[3], s[1], s[3])]
                } else {
                    [0.0; 4]
                };
                // letters that share a pixel cover what both cover of it, as CoreText lays one over the other; while they fade they are one shape, or
                // it would be seen where they lie over each other
                let solid = ((full * ln.alpha - 0.8) / 0.2).clamp(0.0, 1.0);
                let joined = if exact && weight < 1.0 { ADDED } else { halo.max(solid) };
                let inst = |s: &Slot, mode: f32| {
                    let (ax, ay) = (s.at[lv][0] as f32, s.at[lv][1] as f32);
                    let (lw, lh, ro) = (s.size[lv][0] as f32, s.size[lv][1] as f32, reduction_origin(lv));
                    let b = BORDER as f32;
                    GlyphI {
                        o: [o[0], o[1], joined, 0.0],
                        ax: [x[0], x[1], y[0], y[1]],
                        uv: [ax + b + ro + u0 / lk, ay + b + ro + v0 / lk, ax + b + ro + u1 / lk, ay + b + ro + v1 / lk],
                        cell: [ax + 0.5, ay + 0.5, ax + lw + 2.0 * b - 0.5, ay + lh + 2.0 * b - 0.5],
                        p: [k.alpha * ln.alpha, sigma, tpp0 / lk, mode],
                        foot: foot0.map(|v| v / lk),
                        wipe: k.wipe.unwrap_or([0.0; 4]),
                        clip: k.clip,
                        paint: fill.unwrap_or([0.0; 4]),
                        spaint: stroke.unwrap_or([0.0; 4]),
                        grad,
                    }
                };
                let (masks, colors, lit) =
                    if exact { (&mut d.still, &mut d.still_colors, &mut d.still_lit) } else { (&mut d.masks, &mut d.colors, &mut d.lit) };
                if let Some(l) = look.filter(|l| l.lit > 0.0 && !is_color) {
                    let mut i = inst(&cell.mask, NO_STROKE);
                    i.p[0] *= l.lit;
                    if let Some(e) = l.edge {
                        // letters that a wipe of the whole title shows only a part of are lit when they are there
                        let (e, soft) = (pl.along(lay, e), (0.06 * em).max(1.0));
                        let axis = if lay.vertical { 2.0 } else { 1.0 };
                        i.wipe = if ln.rtl { [e - soft, FAR, soft, axis] } else { [-FAR, e + soft, soft, axis] }
                    }
                    lit[cell.mask.page as usize].push(i)
                }
                let mode = if r.strokes == 0 { NO_STROKE } else { 0.0 }
                    + if is_color { LATER } else { 0.0 }
                    + if fill.is_some() { OWN_FILL } else { 0.0 }
                    + if stroke.is_some() { OWN_STROKE } else { 0.0 };
                masks[cell.mask.page as usize].push(inst(&cell.mask, mode));
                if let Some(c) = &cell.color {
                    colors[c.page as usize].push(inst(c, 0.0));
                }
                d.bounds = union(d.bounds, dst);
            }
        }
        self.rules(&mut d, &letters, &paints, whole, frame);
        self.fields(&mut d, &letters);
        d
    }
    /// Another letter of the title in the place of this one: cell and origin.
    pub(super) fn other(&self, seed: u32, ch: &Char, ln: &Line, g: &super::layout::Glyph) -> (u32, [f32; 2]) {
        let (lay, pl) = (self.lay, self.pl);
        let n = lay.glyphs.len() as u32;
        let o = &lay.glyphs[(anim::hash(seed, 3) * n as f32) as usize % n as usize];
        let (oc, ol) = (&lay.chars[o.ch as usize], &lay.lines[lay.chars[o.ch as usize].line as usize]);
        if ol.size != ln.size {
            return (g.cell, pl.glyph(lay, g));
        }
        let at = pl.glyph(lay, o);
        let shift = [pl.along(lay, (ch.x0 + ch.x1) * 0.5) - pl.along(lay, (oc.x0 + oc.x1) * 0.5), pl.middle(lay, ln) - pl.middle(lay, ol)];
        (o.cell, if lay.vertical { [at[0] + shift[1], at[1] + shift[0]] } else { [at[0] + shift[0], at[1] + shift[1]] })
    }
    fn rect(&self, r: [f32; 4], radius: f32, k: &Move, alpha: f32, mode: f32, paint: [f32; 4]) -> GlyphI {
        // half a pixel more on every side for the soft edge
        let (w, h) = ((r[2] - r[0]) * 0.5, (r[3] - r[1]) * 0.5);
        let g = 1.0;
        let (o, x, y) = (k.m.at([r[0] - g, r[1] - g]), k.m.dir([2.0 * (w + g), 0.0]), k.m.dir([0.0, 2.0 * (h + g)]));
        GlyphI {
            o: [o[0], o[1], 0.0, 0.0],
            ax: [x[0], x[1], y[0], y[1]],
            uv: [-w - g, -h - g, w + g, h + g],
            cell: [w, h, radius.min(w).min(h), 0.0],
            p: [k.alpha * alpha, 0.0, 1.0, mode],
            foot: [1.0, 0.0, 0.0, 1.0],
            wipe: k.wipe.unwrap_or([0.0; 4]),
            clip: k.clip,
            paint,
            spaint: [0.0; 4],
            grad: [0.5; 4],
        }
    }
    /// Underlines, strikes, the cursor of the typewriter.
    fn rules(&self, d: &mut Drawn, letters: &[Letter], paints: &[(Option<[f32; 4]>, Option<[f32; 4]>)], whole: [f32; 4], frame: [f32; 4]) {
        let (st, lay, pl) = (self.st, self.lay, self.pl);
        let looks = &st.spec.runs.looks;
        let add = |i: GlyphI, d: &mut Drawn| {
            let b = bounds([i.o[0], i.o[1]], [i.ax[0], i.ax[1]], [i.ax[2], i.ax[3]]);
            if b[2] > frame[0] && b[3] > frame[1] && b[0] < frame[2] && b[1] < frame[3] && i.p[0] > 0.0 {
                d.bounds = union(d.bounds, b);
                d.rules.push(i)
            }
        };
        let graded = |i: &mut GlyphI, r: [f32; 4]| {
            let f = |v: f32, a: f32, b: f32| (v - a) / (b - a).max(1e-3);
            if whole[0] < whole[2] {
                i.grad =
                    [f(r[0], whole[0], whole[2]), f(r[1], whole[1], whole[3]), f(r[2], whole[0], whole[2]), f(r[3], whole[1], whole[3])]
            }
        };
        if looks.iter().any(|l| l.underline || l.strike) {
            for (ci, ch) in lay.chars.iter().enumerate() {
                let Some(l) = looks.get((ch.look as usize).wrapping_sub(1)) else { continue };
                if !(l.underline || l.strike) {
                    continue;
                }
                let ln = &lay.lines[ch.line as usize];
                let k = self.motion(ch, ln, letters);
                let next = lay.chars.get(ci + 1).filter(|n| n.line == ch.line && n.look == ch.look && n.x0 >= ch.x0);
                let x = [ch.x0, next.map_or(ch.x1, |n| n.x0)];
                let em = ln.size * pl.kk * l.size;
                let t = (0.055 * em).max(1.0);
                for (on, at) in [(l.underline, 0.56 * em), (l.strike, 0.0)] {
                    if on {
                        let r = pl.part(lay, ln, x, [at - 0.5 * t, at + 0.5 * t]);
                        let own = paints.get(ch.look as usize - 1).and_then(|p| p.0);
                        let mut i = self.rect(
                            r,
                            0.0,
                            &k,
                            ln.alpha,
                            RECT + NO_STROKE + if own.is_some() { OWN_FILL } else { 0.0 },
                            own.unwrap_or([0.0; 4]),
                        );
                        graded(&mut i, r);
                        add(i, d)
                    }
                }
            }
        }
        let (a, p, out) = match self.now.phase {
            Phase::In(p) => (st.a_in, p, false),
            Phase::Out(p) => (st.a_out, p, true),
            Phase::Hold => return,
        };
        if let Some((r, alpha)) = anim::cursor(a, p, out) {
            // behind the letter that is appearing, before the one that is gone (after 0.6 of its turn)
            let n = (r * lay.visible as f32 - if out { 0.4 } else { 1e-3 }).ceil().max(0.0) as u32;
            let seen = lay.chars.iter().rev().find(|c| !c.space && c.order < n);
            let (ln, x) = match seen.or(lay.chars.first()) {
                Some(c) => (&lay.lines[c.line as usize], if seen.is_some() { c.x1 } else { c.x0 }),
                None => return,
            };
            let em = ln.size;
            let r = pl.part(lay, ln, [x + 0.08 * em, x + 0.15 * em], [-0.5 * em * pl.kk, 0.5 * em * pl.kk]);
            let mut i = self.rect(r, 0.0, &Move::NONE, alpha, RECT + NO_STROKE, [0.0; 4]);
            graded(&mut i, r);
            add(i, d)
        }
    }
    /// Fields behind lines and characters.
    fn fields(&self, d: &mut Drawn, letters: &[Letter]) {
        let (st, lay, pl) = (self.st, self.lay, self.pl);
        if let (Some((c, pad, rad)), true) = (st.boxed, st.box_lines) {
            let (c, deco) = (self.enc.swatch(c), &self.deco);
            for ln in &lay.lines {
                let b = pl.line_box(lay, ln, pad);
                let em = ln.size * pl.kk;
                let (cx, cy) = ((b[0] + b[2]) * 0.5, (b[1] + b[3]) * 0.5);
                let m = Aff::about([cx, cy], deco.scale, deco.scale, 0.0, [deco.dx * em, deco.dy * em]);
                let k = if lay.vertical { 1 } else { 0 };
                let (mut r, len) = (b, b[k + 2] - b[k]);
                let range = if ln.rtl { [1.0 - deco.range[1], 1.0 - deco.range[0]] } else { deco.range };
                (r[k], r[k + 2]) = (b[k] + len * range[0], b[k] + len * range[1]);
                if r[k + 2] > r[k] && deco.alpha > 0.0 {
                    d.under.push(self.rect(r, rad * pl.k, &Move { m, ..Move::NONE }, deco.alpha, 0.0, c))
                }
            }
        }
        let looks = &st.spec.runs.looks;
        if looks.iter().all(|l| l.highlight.is_none()) {
            return;
        }
        for (li, ln) in lay.lines.iter().enumerate() {
            let chars = &lay.chars[ln.chars.start as usize..ln.chars.end as usize];
            let mut i = 0;
            while i < chars.len() {
                let (a, look) = (i, chars[i].look);
                while i < chars.len() && chars[i].look == look {
                    i += 1
                }
                let Some((l, c)) = looks.get((look as usize).wrapping_sub(1)).and_then(|l| Some((l, l.highlight?))) else { continue };
                let part = &chars[a..i];
                let x = part.iter().filter(|c| !c.space).fold([f32::INFINITY, f32::NEG_INFINITY], |x, c| [x[0].min(c.x0), x[1].max(c.x1)]);
                if x[0] >= x[1] {
                    continue;
                }
                // it comes and goes with its letters, and moves with them when they move together
                let moves: Vec<Move> = part.iter().filter(|c| !c.space).map(|c| self.motion(c, &lay.lines[li], letters)).collect();
                let alpha = moves.iter().map(|m| m.alpha).sum::<f32>() / moves.len().max(1) as f32;
                let together = moves.iter().all(|m| m.m == moves[0].m);
                let k = Move { m: if together { moves[0].m } else { Aff::ID }, wipe: moves[0].wipe, clip: moves[0].clip, ..Move::NONE };
                let em = ln.size * l.size;
                let half = 0.58 * em * pl.kk;
                let r = pl.part(lay, ln, [x[0] - 0.12 * em, x[1] + 0.12 * em], [-half, half]);
                d.under.push(self.rect(r, 0.1 * em * pl.kk, &k, alpha, 0.0, self.enc.swatch(c)))
            }
        }
    }
}
fn bounds(o: [f32; 2], x: [f32; 2], y: [f32; 2]) -> [f32; 4] {
    let p = [o, [o[0] + x[0], o[1] + x[1]], [o[0] + y[0], o[1] + y[1]], [o[0] + x[0] + y[0], o[1] + x[1] + y[1]]];
    p.iter().fold(NOTHING, |a, p| union(a, [p[0], p[1], p[0], p[1]]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn affine_maps_compose() {
        let a = Aff::about([10.0, 20.0], 2.0, 0.5, 0.7, [3.0, -4.0]);
        let b = Aff::about([-5.0, 1.0], 1.0, 1.0, -0.2, [1.0, 1.0]);
        let (p, q) = (a.after(&b).at([7.0, 9.0]), a.at(b.at([7.0, 9.0])));
        assert!((p[0] - q[0]).abs() < 1e-4 && (p[1] - q[1]).abs() < 1e-4);
        assert_eq!(Aff::about([4.0, 5.0], 1.0, 1.0, 0.0, [0.0, 0.0]), Aff::ID);
        // the pivot stays
        let p = Aff::about([10.0, 20.0], 2.0, 0.5, 0.7, [0.0; 2]).at([10.0, 20.0]);
        assert!((p[0] - 10.0).abs() < 1e-5 && (p[1] - 20.0).abs() < 1e-5);
        let i = a.inverse().unwrap();
        let d = a.dir([1.0, 0.0]);
        assert!((i[0] * d[0] + i[2] * d[1] - 1.0).abs() < 1e-5 && (i[1] * d[0] + i[3] * d[1]).abs() < 1e-5);
        assert!(Aff::about([0.0; 2], 0.0, 1.0, 0.0, [0.0; 2]).inverse().is_none());
    }
}
