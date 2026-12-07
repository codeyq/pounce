//! Painter: records primitives as instances of the uber shader. All coordinates are points, y down; edges of axis-aligned shapes are
//! snapped to device pixels so that fills and hairlines stay crisp.
use super::atlas::{Atlas, Slot};
use super::icons::Icons;
use super::{Hook, Prep, Prepass, Shader};
use crate::color::Color;
use crate::text::{Elide, Font, Line, Text, ct};
use pn_base::{Rect, Vec2, rect, vec2};
use pn_gpu::{Buf, Tex};
use std::sync::Arc;

mod flatten;
mod media;
mod shapes;
mod text;
pub use flatten::*;

#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Inst {
    pub rect: [f32; 4],
    pub a: [f32; 4],
    pub b: [f32; 4],
    pub c0: [u16; 4],
    pub c1: [u16; 4],
    pub c2: [u16; 4],
    pub kind: u32,
    pub clip: u32,
    pub aux: [f32; 4],
}
const Z: Inst = Inst { rect: [0.0; 4], a: [0.0; 4], b: [0.0; 4], c0: [0; 4], c1: [0; 4], c2: [0; 4], kind: 0, clip: 0, aux: [0.0; 4] };
mod k {
    pub const RECT: u32 = 0;
    pub const SHADOW: u32 = 1;
    pub const GLYPH: u32 = 2;
    pub const EMOJI: u32 = 3;
    pub const SEG: u32 = 4;
    pub const ARC: u32 = 5;
    pub const IMAGE: u32 = 6;
    pub const POLY: u32 = 7;
    pub const CHECK: u32 = 8;
    pub const AREA: u32 = 9;
    /// Rect without antialiasing: whole device pixels, square corners, no border.
    pub const FLAT: u32 = 1 << 10;
}
/// 1.0 as a half float.
const HALF_ONE: u16 = 0x3C00;
/// Device pixels from which an opaque rect is drawn by itself.
const LARGE: f32 = 4096.0;
fn is_large(i: &Inst, c: &Clip) -> bool {
    let w = i.rect[2].min(c.rect[2]) - i.rect[0].max(c.rect[0]);
    let h = i.rect[3].min(c.rect[3]) - i.rect[1].max(c.rect[1]);
    w > 0.0 && h > 0.0 && w * h >= LARGE && c.radii == [0.0; 4]
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable, PartialEq)]
pub(crate) struct Clip {
    pub rect: [f32; 4],
    pub radii: [f32; 4],
}
pub(crate) enum Op {
    Batch {
        first: u32,
        count: u32,
        tex: Vec<Tex>,
    },
    /// Large plain rects: nothing to compute per pixel. Opaque ones are not blended, so that what they hide costs nothing.
    Flat {
        first: u32,
        count: u32,
        opaque: bool,
    },
    Shader {
        rect: [f32; 4],
        radii: [f32; 4],
        clip: u32,
        shader: Arc<Shader>,
        uniforms: Vec<u8>,
        tex: Vec<Tex>,
        bufs: Vec<Buf>,
    },
    Hook {
        rect: [f32; 4],
        clip: u32,
        f: Hook,
    },
}
#[derive(Default)]
pub(crate) struct LayerBuf {
    pub z: i32,
    pub seq: u32,
    pub insts: Vec<Inst>,
    pub ops: Vec<Op>,
    start: u32,
    tex: Vec<Tex>,
    mode: Mode,
}
#[derive(Copy, Clone, Default, PartialEq)]
enum Mode {
    #[default]
    Any,
    /// Large plain rects.
    Flat { opaque: bool },
}
impl LayerBuf {
    fn flush(&mut self) {
        let n = self.insts.len() as u32;
        if n > self.start {
            let (first, count) = (self.start, n - self.start);
            let tex = std::mem::take(&mut self.tex);
            self.ops.push(match self.mode {
                Mode::Any => Op::Batch { first, count, tex },
                Mode::Flat { opaque } => Op::Flat { first, count, opaque },
            });
            self.start = n;
        }
    }
    fn mode(&mut self, m: Mode) {
        if self.mode != m {
            self.flush();
            self.mode = m;
        }
    }
}

/// Paint of a shape.
#[derive(Copy, Clone, Debug, PartialEq)]
pub enum Fill {
    Solid(Color),
    /// Gradient along `dir` in the unit square of the shape: (1,0) = left to right, (0,1) = top to bottom.
    Linear(Color, Color, Vec2),
    /// Center to edge.
    Radial(Color, Color),
    /// Full hue sweep along `dir`.
    Hue(Vec2),
}
impl From<Color> for Fill {
    fn from(c: Color) -> Fill {
        Fill::Solid(c)
    }
}
impl Fill {
    pub fn vertical(top: Color, bottom: Color) -> Fill {
        Fill::Linear(top, bottom, vec2(0.0, 1.0))
    }
    pub fn horizontal(left: Color, right: Color) -> Fill {
        Fill::Linear(left, right, vec2(1.0, 0.0))
    }
}
/// Corner radii.
#[derive(Copy, Clone, Debug, Default, PartialEq)]
pub struct Radii {
    pub tl: f32,
    pub tr: f32,
    pub br: f32,
    pub bl: f32,
}
impl From<f32> for Radii {
    fn from(r: f32) -> Radii {
        Radii { tl: r, tr: r, br: r, bl: r }
    }
}
impl Radii {
    pub const fn top(r: f32) -> Radii {
        Radii { tl: r, tr: r, br: 0.0, bl: 0.0 }
    }
    pub const fn bottom(r: f32) -> Radii {
        Radii { tl: 0.0, tr: 0.0, br: r, bl: r }
    }
    pub const fn left(r: f32) -> Radii {
        Radii { tl: r, tr: 0.0, br: 0.0, bl: r }
    }
    pub const fn right(r: f32) -> Radii {
        Radii { tl: 0.0, tr: r, br: r, bl: 0.0 }
    }
    pub const NONE: Radii = Radii::top(0.0);
}
/// Soft drop shadow. `blur` is the CSS blur radius (two sigma).
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Shadow {
    pub dx: f32,
    pub dy: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}
/// Filled, bordered box.
#[derive(Copy, Clone, Debug)]
pub struct BoxStyle {
    pub fill: Fill,
    pub radii: Radii,
    /// Width in points and color, drawn inside the edge.
    pub border: Option<(f32, Color)>,
}
impl BoxStyle {
    pub fn new(fill: impl Into<Fill>) -> Self {
        BoxStyle { fill: fill.into(), radii: Radii::NONE, border: None }
    }
    pub fn radius(mut self, r: impl Into<Radii>) -> Self {
        self.radii = r.into();
        self
    }
    pub fn border(mut self, w: f32, c: Color) -> Self {
        self.border = Some((w, c));
        self
    }
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Align {
    #[default]
    Left,
    Center,
    Right,
}
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default)]
pub enum Sampling {
    #[default]
    Linear,
    Nearest,
}
/// How to draw a texture.
#[derive(Copy, Clone, Debug)]
pub struct ImageOpts {
    /// Texture coordinates of the rect's corners (x0, y0, x1, y1).
    pub uv: [f32; 4],
    pub radius: f32,
    pub tint: Color,
    pub border: Option<(f32, Color)>,
    pub sampling: Sampling,
    /// Ignore texture alpha.
    pub opaque: bool,
    /// Texture has straight (not premultiplied) alpha.
    pub straight: bool,
    /// Texture holds sRGB-encoded colors (converted on Display P3 targets). false = already encoded for the target.
    pub srgb: bool,
    /// Luminance only (disabled objects).
    pub grey: bool,
}
impl Default for ImageOpts {
    fn default() -> Self {
        ImageOpts {
            uv: [0.0, 0.0, 1.0, 1.0],
            radius: 0.0,
            tint: Color::WHITE,
            border: None,
            sampling: Sampling::Linear,
            opaque: false,
            straight: false,
            srgb: true,
            grey: false,
        }
    }
}

struct ClipTop {
    id: u32,
    rect: Rect,
    px: [f32; 4],
    /// Edges (left, top, right, bottom) that belong to a scrolling container: content may legitimately be cut there.
    scroll: [bool; 4],
}

/// Records one frame.
pub struct Painter {
    /// Large plain areas are drawn by themselves (off: everything through the general shader, for comparison in tests).
    pub(crate) split: bool,
    /// Device pixels per point.
    pub scale: f32,
    pub text: Text,
    pub icons: Icons,
    pub(crate) mask: Atlas,
    pub(crate) emoji: Atlas,
    pub(crate) layers: Vec<LayerBuf>,
    spare: Vec<LayerBuf>,
    cur: usize,
    pub(crate) clips: Vec<Clip>,
    stack: Vec<ClipTop>,
    pub(crate) points: Vec<[f32; 2]>,
    pub(crate) pre: Vec<Prepass>,
    alpha: f32,
    alphas: Vec<f32>,
    color_faces: Vec<bool>,
    p3: bool,
    /// false = measure only, nothing is recorded.
    pub enabled: bool,
    pub size: Vec2,
    glyphs: u32,
    tmp: Vec<Vec2>,
    /// So many shapes of this pass had a place that is no number: they are not drawn.
    pub nowhere: u32,
    /// Texts drawn while a row is recorded: what a list row says when nobody names it.
    pub(crate) words: Option<Vec<String>>,
    /// Text runs of the frame, recorded for `consistency_audit`.
    pub(crate) audit: Option<Vec<TextRun>>,
    /// Icons too.
    pub(crate) audit_icons: bool,
    /// Icon names that were asked for and do not exist.
    pub(crate) missing_icons: Vec<String>,
}
/// Where a piece of text was drawn.
#[derive(Clone, Debug)]
pub(crate) struct TextRun {
    pub text: Box<str>,
    pub rect: Rect,
    pub clip: Rect,
    pub scroll: [bool; 4],
    pub color: Color,
    pub layer: usize,
    /// Instances of the layer recorded before the text.
    pub at: usize,
    pub size: f32,
    pub icon: bool,
}
impl Painter {
    pub fn new() -> Painter {
        Painter {
            split: true,
            scale: 2.0,
            text: Text::new(),
            icons: Icons::default(),
            mask: Atlas::new(1024, 4096, 1),
            emoji: Atlas::new(256, 2048, 4),
            layers: vec![],
            spare: vec![],
            cur: 0,
            clips: vec![],
            stack: vec![],
            points: vec![],
            pre: vec![],
            alpha: 1.0,
            alphas: vec![],
            color_faces: vec![],
            p3: false,
            enabled: true,
            size: vec2(0.0, 0.0),
            glyphs: 0,
            tmp: vec![],
            nowhere: 0,
            words: None,
            audit: None,
            audit_icons: false,
            missing_icons: vec![],
        }
    }
    /// Start a frame of `size` points. `p3` = the target is Display P3.
    /// `advance` = first pass of a displayed frame (ages caches).
    pub(crate) fn begin(&mut self, size: Vec2, scale: f32, p3: bool, advance: bool) {
        if scale != self.scale || p3 != self.p3 {
            self.mask.clear();
            self.emoji.clear();
        }
        self.scale = scale;
        self.p3 = p3;
        self.size = size;
        if advance {
            self.mask.begin_frame();
            self.emoji.begin_frame();
            self.text.next_frame();
        }
        for mut l in self.layers.drain(..) {
            l.insts.clear();
            l.ops.clear();
            l.tex.clear();
            l.mode = Mode::Any;
            l.start = 0;
            self.spare.push(l);
        }
        self.clips.clear();
        self.stack.clear();
        self.points.clear();
        self.nowhere = 0;
        self.pre.clear();
        self.alphas.clear();
        self.alpha = 1.0;
        self.glyphs = 0;
        self.enabled = true;
        if let Some(a) = &mut self.audit {
            a.clear();
        }
        let full = [0.0, 0.0, (size.x * scale).ceil(), (size.y * scale).ceil()];
        self.clips.push(Clip { rect: full, radii: [0.0; 4] });
        self.stack.push(ClipTop { id: 0, rect: rect(0.0, 0.0, size.x, size.y), px: full, scroll: [false; 4] });
        self.cur = self.new_layer(0);
    }
    fn new_layer(&mut self, z: i32) -> usize {
        let mut l = self.spare.pop().unwrap_or_default();
        l.z = z;
        l.seq = self.layers.len() as u32;
        self.layers.push(l);
        self.layers.len() - 1
    }
    /// Finish recording; layers sorted bottom to top.
    pub(crate) fn finish(&mut self) {
        for l in &mut self.layers {
            l.flush();
        }
        self.layers.sort_by_key(|l| (l.z, l.seq));
    }
    /// Record into a new layer above everything with a smaller z. Returns the layer to restore.
    pub fn push_layer(&mut self, z: i32) -> usize {
        let old = self.cur;
        self.cur = self.new_layer(z);
        self.stack.push(ClipTop { id: 0, rect: rect(0.0, 0.0, self.size.x, self.size.y), px: self.clips[0].rect, scroll: [false; 4] });
        old
    }
    pub fn pop_layer(&mut self, old: usize) {
        self.stack.pop();
        self.cur = old;
    }
    /// Size of the surface in device pixels.
    pub fn pixel_size(&self) -> (u32, u32) {
        ((self.size.x * self.scale).round() as u32, (self.size.y * self.scale).round() as u32)
    }
    /// (instances, glyphs, draw operations) recorded so far.
    pub fn stats(&self) -> (usize, usize, usize) {
        (self.layers.iter().map(|l| l.insts.len()).sum(), self.glyphs as usize, self.layers.iter().map(|l| l.ops.len()).sum())
    }

    // ---------------------------------------------------------------- state
    pub fn clip_rect(&self) -> Rect {
        self.stack.last().unwrap().rect
    }
    /// Intersect the clip with a rect (snapped to pixels).
    pub fn push_clip(&mut self, r: Rect) {
        self.push_clip_rounded(r, 0.0)
    }
    /// Intersect the clip; corners are rounded when the rect is not cut by the parent clip.
    pub fn push_clip_rounded(&mut self, r: Rect, radii: impl Into<Radii>) {
        let top = self.stack.last().unwrap();
        let s = self.scale;
        let p = [(r.x * s).round(), (r.y * s).round(), (r.r() * s).round(), (r.b() * s).round()];
        let q = [p[0].max(top.px[0]), p[1].max(top.px[1]), p[2].min(top.px[2]), p[3].min(top.px[3])];
        let q = [q[0], q[1], q[2].max(q[0]), q[3].max(q[1])];
        let scroll = std::array::from_fn(|i| top.scroll[i] && q[i] == top.px[i]);
        let rr: Radii = radii.into();
        let keep = |a: bool, v: f32| if a { v * s } else { 0.0 };
        let (l, t, rt, b) = (q[0] == p[0], q[1] == p[1], q[2] == p[2], q[3] == p[3]);
        let radii = [keep(l && t, rr.tl), keep(rt && t, rr.tr), keep(rt && b, rr.br), keep(l && b, rr.bl)];
        let c = Clip { rect: q, radii };
        let id = match self.clips.iter().rposition(|x| *x == c) {
            Some(i) => i,
            None => {
                self.clips.push(c);
                self.clips.len() - 1
            }
        };
        self.stack.push(ClipTop { id: id as u32, rect: rect(q[0] / s, q[1] / s, (q[2] - q[0]) / s, (q[3] - q[1]) / s), px: q, scroll });
    }
    /// Clip of a scrolling container.
    pub fn push_scroll_clip(&mut self, r: Rect) {
        let s = self.scale;
        let own = [(r.x * s).round(), (r.y * s).round(), (r.r() * s).round(), (r.b() * s).round()];
        self.push_clip(r);
        let top = self.stack.last_mut().unwrap();
        for i in 0..4 {
            top.scroll[i] |= top.px[i] == own[i];
        }
    }
    pub fn pop_clip(&mut self) {
        if self.stack.len() > 1 {
            self.stack.pop();
        }
    }
    /// Multiply the opacity of everything until `pop_alpha`.
    pub fn push_alpha(&mut self, a: f32) {
        self.alphas.push(self.alpha);
        self.alpha *= a;
    }
    /// What says where the keyboard is does not fade with what it is around.
    pub(crate) fn push_opaque(&mut self) {
        self.alphas.push(self.alpha);
        self.alpha = 1.0;
    }
    pub fn pop_alpha(&mut self) {
        if let Some(a) = self.alphas.pop() {
            self.alpha = a;
        }
    }
    /// Is any part of the rect inside the clip?
    pub fn visible(&self, r: Rect) -> bool {
        r.overlaps(&self.clip_rect())
    }
    /// Round to device pixels.
    pub fn snap(&self, v: f32) -> f32 {
        (v * self.scale).round() / self.scale
    }
    pub fn snap_rect(&self, r: Rect) -> Rect {
        let (x, y) = (self.snap(r.x), self.snap(r.y));
        rect(x, y, self.snap(r.r()) - x, self.snap(r.b()) - y)
    }
    /// A line's width in whole device pixels.
    pub fn grid_width(&self, w: f32) -> f32 {
        (w * self.scale).round().max(1.0) / self.scale
    }
    /// Where the middle of a horizontal or vertical line of this width lies so that its edges are device pixels.
    pub fn on_grid(&self, p: Vec2, w: f32) -> Vec2 {
        let half = (w * self.scale).round().max(1.0) * 0.5;
        let f = |v: f32| ((v * self.scale - half).round() + half) / self.scale;
        vec2(f(p.x), f(p.y))
    }
    /// Thickness of one device pixel in points.
    pub fn hair(&self) -> f32 {
        1.0 / self.scale
    }
    fn px(&self, r: Rect) -> [f32; 4] {
        let s = self.scale;
        [(r.x * s).round(), (r.y * s).round(), (r.r() * s).round(), (r.b() * s).round()]
    }
    #[inline]
    fn push(&mut self, mut i: Inst) {
        // a place that is no number never gets to the GPU
        if !i.rect.iter().all(|x| x.is_finite()) {
            self.nowhere += 1;
            return;
        }
        let top = self.stack.last().unwrap();
        let c = &top.px;
        if i.rect[0] >= c[2] || i.rect[1] >= c[3] || i.rect[2] <= c[0] || i.rect[3] <= c[1] || !self.enabled || self.alpha <= 0.0 {
            return;
        }
        i.clip = top.id;
        let flat = self.split && i.kind == k::RECT | k::FLAT && is_large(&i, &self.clips[i.clip as usize]);
        let l = &mut self.layers[self.cur];
        l.mode(if flat { Mode::Flat { opaque: i.c0[3] == HALF_ONE } } else { Mode::Any });
        l.insts.push(i);
    }
    #[inline]
    fn col(&self, c: Color) -> [u16; 4] {
        if self.alpha == 1.0 { c.half() } else { c.fade(self.alpha).half() }
    }
    fn paint(&self, i: &mut Inst, f: Fill) {
        match f {
            Fill::Solid(c) => i.c0 = self.col(c),
            Fill::Linear(a, b, d) => {
                i.c0 = self.col(a);
                i.c1 = self.col(b);
                i.a[2] = d.x;
                i.a[3] = d.y;
                i.kind |= 1 << 8;
            }
            Fill::Radial(a, b) => {
                i.c0 = self.col(a);
                i.c1 = self.col(b);
                i.kind |= 1 << 11;
            }
            Fill::Hue(d) => {
                i.c0 = self.col(Color::WHITE);
                i.a[2] = d.x;
                i.a[3] = d.y;
                i.kind |= 1 << 9;
            }
        }
    }

    // ---------------------------------------------------------------- boxes
    /// Fill a rect (edges snapped to pixels).
    pub fn rect(&mut self, r: Rect, fill: impl Into<Fill>) {
        self.boxed(r, &BoxStyle::new(fill))
    }
    pub fn rrect(&mut self, r: Rect, radii: impl Into<Radii>, fill: impl Into<Fill>) {
        self.boxed(r, &BoxStyle::new(fill).radius(radii))
    }
    /// Border only, inside the rect's edge.
    pub fn stroke(&mut self, r: Rect, radii: impl Into<Radii>, w: f32, c: Color) {
        self.boxed(r, &BoxStyle::new(Color::CLEAR).radius(radii).border(w, c))
    }
    pub fn boxed(&mut self, r: Rect, st: &BoxStyle) {
        let p = self.px(r);
        self.boxed_px(p, st);
    }
    /// Like `boxed` without pixel snapping: for shapes that move continuously.
    pub fn boxed_free(&mut self, r: Rect, st: &BoxStyle) {
        let s = self.scale;
        self.boxed_px([r.x * s, r.y * s, r.r() * s, r.b() * s], st);
    }
    fn boxed_px(&mut self, p: [f32; 4], st: &BoxStyle) {
        if p[2] <= p[0] || p[3] <= p[1] {
            return;
        }
        let s = self.scale;
        let (hx, hy) = ((p[2] - p[0]) * 0.5, (p[3] - p[1]) * 0.5);
        let m = hx.min(hy);
        let rr = [st.radii.tl, st.radii.tr, st.radii.br, st.radii.bl].map(|v| (v * s).min(m).max(0.0));
        let snapped = p.iter().all(|v| v.fract() == 0.0);
        let e = if snapped { 0.0 } else { 1.0 };
        let bw = st.border.map_or(0.0, |b| (b.0 * s).round().max(1.0));
        let mut i = Inst {
            rect: [(p[0] - e).floor(), (p[1] - e).floor(), (p[2] + e).ceil(), (p[3] + e).ceil()],
            a: [(p[0] + p[2]) * 0.5, (p[1] + p[3]) * 0.5, 0.0, 0.0],
            b: rr,
            aux: [hx, hy, bw, 0.0],
            kind: k::RECT,
            ..Z
        };
        self.paint(&mut i, st.fill);
        if let Some((_, c)) = st.border {
            i.c2 = self.col(c);
        }
        if snapped && bw == 0.0 && rr == [0.0; 4] {
            i.kind |= k::FLAT;
        }
        // The inside of a large box is plain; only its edges need the distance.
        let m = rr.iter().fold(bw, |a, b| a.max(*b)).ceil();
        let inner = [p[0].ceil() + m, p[1].ceil() + m, p[2].floor() - m, p[3].floor() - m];
        let solid = matches!(st.fill, Fill::Solid(_));
        if solid && self.split && i.kind & k::FLAT == 0 && (inner[2] - inner[0]).max(0.0) * (inner[3] - inner[1]).max(0.0) >= LARGE {
            let q = i.rect;
            for r in [
                [q[0], q[1], q[2], inner[1]],
                [q[0], inner[3], q[2], q[3]],
                [q[0], inner[1], inner[0], inner[3]],
                [inner[2], inner[1], q[2], inner[3]],
            ] {
                self.push(Inst { rect: r, ..i });
            }
            i.rect = inner;
            i.kind |= k::FLAT;
        }
        self.push(i);
    }
    /// Soft shadow of a box. With `cut`, nothing is drawn under the box itself (for translucent boxes).
    pub fn shadow(&mut self, r: Rect, radius: f32, sh: &Shadow, cut: bool) {
        let s = self.scale;
        let p = self.px(r);
        let sp = sh.spread * s;
        let q = [p[0] + sh.dx * s - sp, p[1] + sh.dy * s - sp, p[2] + sh.dx * s + sp, p[3] + sh.dy * s + sp];
        let sigma = (sh.blur * s * 0.5).max(0.5);
        let e = (sigma * 3.0).ceil();
        let (hx, hy) = ((q[2] - q[0]) * 0.5, (q[3] - q[1]) * 0.5);
        if hx <= 0.0 || hy <= 0.0 {
            return;
        }
        let corner = ((radius + sh.spread).max(0.0) * s).min(hx).min(hy);
        let i = Inst {
            rect: [q[0] - e, q[1] - e, q[2] + e, q[3] + e],
            a: [(q[0] + q[2]) * 0.5, (q[1] + q[3]) * 0.5, (p[0] + p[2]) * 0.5, (p[1] + p[3]) * 0.5],
            b: [sigma, corner, (radius * s).min((p[2] - p[0]) * 0.5).min((p[3] - p[1]) * 0.5), 0.0],
            aux: [hx, hy, (p[2] - p[0]) * 0.5, (p[3] - p[1]) * 0.5],
            c0: self.col(sh.color),
            kind: k::SHADOW | (cut as u32) << 8,
            ..Z
        };
        self.push(i);
    }
    /// Multi-stop gradient strip (stops sorted, 0..1). Only the outer corners are rounded.
    pub fn gradient(&mut self, r: Rect, radius: f32, vertical: bool, stops: &[(f32, Color)]) {
        for (n, w) in stops.windows(2).enumerate() {
            let (a, b) = (w[0].0, w[1].0);
            let q = if vertical { rect(r.x, r.y + r.h * a, r.w, r.h * (b - a)) } else { rect(r.x + r.w * a, r.y, r.w * (b - a), r.h) };
            let (first, last) = (n == 0, n + 2 == stops.len());
            let pick = |on: bool| if on { radius } else { 0.0 };
            let rr = if vertical {
                Radii { tl: pick(first), tr: pick(first), br: pick(last), bl: pick(last) }
            } else {
                Radii { tl: pick(first), bl: pick(first), tr: pick(last), br: pick(last) }
            };
            self.rrect(q, rr, Fill::Linear(w[0].1, w[1].1, if vertical { vec2(0.0, 1.0) } else { vec2(1.0, 0.0) }));
        }
    }
    /// Two-tone checkerboard (transparency backdrop).
    pub fn checker(&mut self, r: Rect, radius: f32, cell: f32, c0: Color, c1: Color) {
        let p = self.px(r);
        let (hx, hy) = ((p[2] - p[0]) * 0.5, (p[3] - p[1]) * 0.5);
        let s = self.scale;
        let i = Inst {
            rect: p,
            a: [(p[0] + p[2]) * 0.5, (p[1] + p[3]) * 0.5, 0.0, 0.0],
            b: [(radius * s).min(hx).min(hy); 4],
            aux: [hx, hy, cell * s, 0.0],
            c0: self.col(c0),
            c1: self.col(c1),
            kind: k::CHECK,
            ..Z
        };
        self.push(i);
    }
    /// Horizontal line of one device pixel, snapped.
    pub fn hline(&mut self, x: f32, y: f32, w: f32, c: Color) {
        let h = self.hair();
        let y = self.snap(y);
        self.rect(rect(x, y, w, h), c);
    }
    pub fn vline(&mut self, x: f32, y: f32, h: f32, c: Color) {
        let w = self.hair();
        let x = self.snap(x);
        self.rect(rect(x, y, w, h), c);
    }
}
impl Default for Painter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::render::{FrameOpts, Renderer};
    use crate::theme::T11;
    /// Large plain areas take a path of their own; the picture is the same to the last bit.
    #[test]
    fn plain_areas_look_the_same_by_themselves() {
        for scale in [1.0f32, 1.5, 2.0] {
            let picture = |split: bool| {
                let mut p = Painter::new();
                p.split = split;
                p.begin(vec2(420.0, 300.0), scale, false, true);
                p.rect(rect(0.0, 0.0, 420.0, 300.0), Color::hex(0x1E1E1E));
                for i in 0..6 {
                    let o = i as f32 * 7.3;
                    p.text_in(rect(10.0, 10.0 + o, 300.0, 16.0), "Under and over 字", T11, Color::WHITE, Align::Left);
                    p.rect(rect(20.0 + o, 30.0 + o, 180.0, 90.0), Color::hex(0x303030 + i * 0x080400));
                    p.boxed(
                        rect(40.0 + o * 3.0, 60.0 + o, 160.0, 120.0),
                        &BoxStyle::new(Color::hex(0x3A5070).alpha(0.35 + i as f32 * 0.1))
                            .radius(3.0 + i as f32)
                            .border(1.0, Color::WHITE.alpha(0.4)),
                    );
                    p.boxed_free(rect(210.3 + o, 20.7, 120.4, 200.2), &BoxStyle::new(Color::hex(0x705030)).radius(9.0));
                    p.push_alpha(0.6);
                    p.rect(rect(120.0, 150.0 + o, 200.0, 80.0), Color::hex(0x208040));
                    p.pop_alpha();
                    p.push_clip_rounded(rect(250.0, 200.0, 150.0, 90.0), 12.0);
                    p.rect(rect(240.0, 190.0, 200.0, 120.0), Color::hex(0x604060 + i * 0x101010));
                    p.pop_clip();
                    p.boxed(
                        rect(5.0, 200.0, 220.0, 90.0),
                        &BoxStyle::new(Fill::vertical(Color::hex(0x402020), Color::hex(0x204060))).radius(6.0),
                    );
                    p.line(vec2(0.0, o * 8.0), vec2(400.0, 300.0 - o), 1.5, Color::hex(0xD0D060));
                }
                p.finish();
                let flat: usize = p.layers.iter().map(|l| l.ops.iter().filter(|o| matches!(o, Op::Flat { .. })).count()).sum();
                let o = FrameOpts { clear: Color::BLACK, wide: false, headroom: 1.0, time: 0.0 };
                let (w, h) = p.pixel_size();
                (Renderer::new().unwrap().render_rgba8(&mut p, w, h, &o).unwrap().0, flat)
            };
            let ((a, na), (b, nb)) = (picture(false), picture(true));
            assert!(na == 0 && nb > 8, "{na} {nb}");
            assert_eq!(a.len(), b.len());
            assert_eq!(a.iter().zip(&b).filter(|(x, y)| x != y).count(), 0, "at {scale}x");
        }
    }
}

#[cfg(test)]
mod nowhere {
    use crate::prelude::*;
    /// A shape whose place is no number never gets to the GPU; the others do.
    #[test]
    fn what_has_no_place_is_not_drawn() {
        let mut h = Headless::new(200.0, 100.0, 1.0);
        let mut seen = (0, 0, 0);
        h.step(0.01, &mut |ui: &mut Ui| {
            let n = |ui: &Ui| ui.draw.layers.iter().map(|l| l.insts.len()).sum::<usize>();
            let start = n(ui);
            let bad = [f32::NAN, f32::INFINITY, f32::NEG_INFINITY];
            for x in bad {
                ui.draw.rect(rect(x, 10.0, 20.0, 20.0), Color::WHITE);
                ui.draw.stroke(rect(10.0, 10.0, x, 20.0), R6, 2.0, Color::WHITE);
                ui.draw.line(vec2(x, 1.0), vec2(20.0, 20.0), 2.0, Color::WHITE);
                ui.draw.ring(vec2(20.0, 20.0), x, 2.0, Color::WHITE);
                ui.draw.poly(&[vec2(x, 1.0), vec2(20.0, 1.0), vec2(20.0, 20.0)], Color::WHITE, None);
                ui.draw.dashed_rect(rect(10.0, x, 20.0, 20.0), 2.0, Color::WHITE, 7.0, 5.0, 0.0);
            }
            let after = n(ui);
            let wrong = ui.draw.layers.iter().flat_map(|l| &l.insts).filter(|i| i.rect.iter().any(|v| !v.is_finite())).count();
            ui.draw.rect(rect(10.0, 10.0, 20.0, 20.0), Color::WHITE);
            seen = (wrong, ui.draw.nowhere, n(ui) - after);
            let _ = start;
        });
        assert_eq!((seen.0, seen.2), (0, 1), "{seen:?}");
        assert!(seen.1 > 0, "{seen:?}");
    }
}
