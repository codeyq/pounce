//! The last step to the screen: a display-encoded composite becomes pixels of the CAMetalLayer (Display P3, extended when EDR is on), scaled
//! with the right filter and covered with the analysis overlays a colorist needs.
//!
//! `Viewer::prepare` records the resampling passes and returns a `Prepared` picture that draws inside any open pass (the UI's); `Viewer::draw`
//! does both into a texture.
use crate::scopes::Source;
use crate::*;
use serde::{Deserialize, Serialize};

#[path = "viewer_overlays.rs"]
mod overlays;
#[path = "viewer_probe.rs"]
mod probe;
pub use overlays::*;
pub use probe::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Channel {
    #[default]
    Color,
    Red,
    Green,
    Blue,
    Luma,
    Alpha,
    Saturation,
}
#[derive(Copy, Clone, Debug, PartialEq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compare {
    #[default]
    Off,
    /// Line through `at` (fractions of the picture) with its normal at `angle` degrees (0 = the still on the right). `soft`: how far to both sides of it
    /// one picture becomes the other, as a share of the height of the picture.
    Wipe {
        at: [f32; 2],
        angle: f32,
        #[serde(default)]
        soft: f32,
    },
    /// Both pictures whole, program left, still right.
    SideBySide,
    Checker {
        cell: f32,
    },
    Difference {
        gain: f32,
    },
    /// Cross-dissolve: 0 = program, 1 = still.
    Mix {
        amount: f32,
    },
    /// The second picture is a key: outside it only the luma of the first is left, at this level.
    Matte {
        outside: f32,
    },
    /// The second picture is a key: where it is lies a film of colour over the first, so thick.
    Film {
        amount: f32,
    },
}
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Peaking {
    /// sRGB color of sharp edges.
    pub color: [f32; 3],
    /// 0..1.
    pub sensitivity: f32,
    /// Show the picture half desaturated.
    pub desaturate: bool,
}
impl Default for Peaking {
    fn default() -> Self {
        Peaking { color: [1.0; 3], sensitivity: 0.5, desaturate: false }
    }
}
/// Thresholds are code values (0..1).
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Zebra {
    /// Stripes at and above this luma.
    pub high: Option<f32>,
    /// (centre, half width), e.g. 0.70 ± 0.05.
    pub mid: Option<[f32; 2]>,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Warnings {
    pub highlights: bool,
    pub shadows: bool,
    /// Pixels outside this gamut.
    pub gamut: Option<Gamut>,
    /// Pixels with a channel below 0 or above 1.
    pub illegal: bool,
}
/// How light beyond the screen's capability is shown.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HdrPreview {
    #[default]
    RollOff,
    Clip,
}
/// What the render target means.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct Screen {
    /// Display P3 (the app's layer) or sRGB (headless captures).
    pub wide: bool,
    /// Brightest representable linear value relative to SDR white; 1 without EDR.
    pub headroom: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub struct ViewerParams {
    /// Where the whole picture lands in target pixels (x, y, w, h); may reach outside `clip` when zoomed in.
    pub rect: [f32; 4],
    /// Drawn area in target pixels (x, y, w, h).
    pub clip: [f32; 4],
    pub screen: Screen,
    pub hdr: HdrPreview,
    pub channel: Channel,
    pub false_color: Option<FalseColor>,
    /// The curve of the camera whose picture it is (`FalseColor::Camera`).
    pub camera: Option<Transfer>,
    pub peaking: Option<Peaking>,
    pub zebra: Zebra,
    pub warnings: Warnings,
    pub compare: Compare,
    /// Darken outside an aspect ratio: (aspect, opacity).
    pub mask: Option<(f32, f32)>,
    pub alpha_checker: bool,
    /// Draw the line of a wipe (the app draws its own handle instead).
    pub split_line: bool,
    /// The picture stands for one with more pixels that is being made: however large it is seen, its pixels are no squares.
    pub soft: bool,
    /// Target pixels per point (stripe and checker sizes).
    pub scale_factor: f32,
    /// Video levels: this display gets its codes 16 to 235 of 255 for what would be its 0 to 255.
    pub video: Option<std::sync::Arc<DisplayCodes>>,
    /// A LUT between the picture and what is seen: codes to codes of the same space. False colours, zebras, warnings and focus
    /// are of the picture.
    pub lut: Option<MonitorLut>,
}
/// The texture of a LUT (`luts::LutStore::texture`); the same one is equal.
#[derive(Clone)]
pub struct MonitorLut(pub Tex);
impl PartialEq for MonitorLut {
    fn eq(&self, o: &MonitorLut) -> bool {
        self.0.ptr_eq(&o.0)
    }
}
impl std::fmt::Debug for MonitorLut {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "MonitorLut({})", self.0.id())
    }
}
/// Video levels, in codes from 0 to 1: the lowest and how far it goes from there.
pub const VIDEO_LEVELS: [f64; 2] = [16.0 / 255.0, 219.0 / 255.0];
/// Points of the two tables of `levels`.
const LEVELS: usize = 128;
/// What the shader needs for video levels: the matrices to the light of the display and back, code of a light (at squares, where curves are nearly straight),
/// light of a code. One entry that says no otherwise.
fn levels(d: Option<&DisplayCodes>, wide: bool) -> Vec<[f32; 4]> {
    let Some(d) = d else { return vec![[0.0; 4]] };
    let p = d.primaries();
    let back = Gamut::P3D65.to(layer_gamut(wide)).mul(&Mat3(std::array::from_fn(|i| p[i % 3][i / 3])));
    let to = back.inverse();
    if !to.0.iter().all(|v| v.is_finite()) {
        return vec![[0.0; 4]];
    }
    let x = |i: usize| i as f64 / (LEVELS - 1) as f64;
    let mut v = vec![[1.0, VIDEO_LEVELS[0] as f32, VIDEO_LEVELS[1] as f32, 0.0]];
    for m in [to, back] {
        v.extend(m.0.chunks(3).map(|r| [r[0] as f32, r[1] as f32, r[2] as f32, 0.0]));
    }
    let row = |f: &dyn Fn(usize) -> f64| [f(0) as f32, f(1) as f32, f(2) as f32, 0.0];
    v.extend((0..LEVELS).map(|i| row(&|k| d.code(k, x(i) * x(i)))));
    v.extend((0..LEVELS).map(|i| row(&|k| d.curve(k, x(i)))));
    v
}
impl ViewerParams {
    pub fn new(rect: [f32; 4], clip: [f32; 4]) -> ViewerParams {
        ViewerParams {
            rect,
            clip,
            screen: Screen { wide: true, headroom: 1.0 },
            hdr: HdrPreview::RollOff,
            channel: Channel::Color,
            false_color: None,
            camera: None,
            peaking: None,
            zebra: Zebra::default(),
            warnings: Warnings::default(),
            compare: Compare::Off,
            mask: None,
            alpha_checker: false,
            split_line: true,
            soft: false,
            scale_factor: 1.0,
            video: None,
            lut: None,
        }
    }
    /// Largest centred rectangle of the picture's aspect inside `area`, times `zoom`, moved by `pan` target pixels.
    pub fn fit(src: (u32, u32), area: [f32; 4], zoom: f32, pan: [f32; 2]) -> [f32; 4] {
        let k = (area[2] / src.0.max(1) as f32).min(area[3] / src.1.max(1) as f32) * zoom;
        let (w, h) = (src.0 as f32 * k, src.1 as f32 * k);
        [area[0] + (area[2] - w) * 0.5 + pan[0], area[1] + (area[3] - h) * 0.5 + pan[1], w, h]
    }
}

// ------------------------------------------------------------------ GPU mirrors
const MAX_ZONES: usize = 16;
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct VwSrc {
    map: [f32; 4],
    size: [f32; 4],
    to_layer: M3,
    tf: Tf,
    hdr: [f32; 4],
    luma: [f32; 4],
    luma_lin: [f32; 4],
    mode: [u32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct VwU {
    target: [f32; 4],
    rect: [f32; 4],
    rect2: [f32; 4],
    clip: [f32; 4],
    out: [f32; 4],
    split: [f32; 4],
    cmp: [f32; 4],
    zebra: [f32; 4],
    peak: [f32; 4],
    warn: [f32; 4],
    mask: [f32; 4],
    misc: [f32; 4],
    peak2: [f32; 4],
    sel: [u32; 4],
    gamut: M3,
    zone: [[[f32; 4]; 2]; MAX_ZONES],
    a: VwSrc,
    b: VwSrc,
}
const _: () = assert!(size_of::<VwSrc>() == 192 && size_of::<VwU>() == 224 + 48 + 512 + 384);

fn lib() -> Result<Lib> {
    static S: OnceLock<String> = OnceLock::new();
    gpu().compile("viewer", S.get_or_init(|| format!("{}\n{}", pn_color::MSL, include_str!("shaders/viewer.metal"))))
}
/// Which of the shaders: `One` is a single picture in all of its channels without video levels, `Soft` a split that is soft.
#[derive(Copy, Clone, PartialEq)]
enum Way {
    One,
    Any,
    Soft,
}
fn pso(f: Fmt, way: Way) -> Result<RenderPso> {
    let constants = [(0, Const::Bool(way == Way::Soft)), (1, Const::Bool(way == Way::One))];
    gpu().render_pipeline(&lib()?, &PipelineDesc { vs: "vw_vs", fs: "vw_fs", color: &[f], blend: Blend::Premul, constants: &constants })
}
pub(crate) fn kernel(name: &str) -> Result<ComputePso> {
    gpu().compute_pipeline(&lib()?, name, &[])
}
/// Compile the pipelines for a target format ahead of first use.
pub fn warm(f: Fmt) -> Result<()> {
    pso(f, Way::One)?;
    kernel("vw_scale")?;
    kernel("vw_scale_line")?;
    kernel("vw_lut")?;
    kernel("vw_probe")?;
    pso(f, Way::Any)?;
    pso(f, Way::Soft).map(|_| ())
}
fn layer_gamut(wide: bool) -> Gamut {
    if wide { Gamut::P3D65 } else { Gamut::Rec709 }
}
/// sRGB swatch → linear layer color.
fn layer_color(c: [f32; 3], wide: bool) -> [f32; 4] {
    let l = Gamut::Rec709.to(layer_gamut(wide)).apply(c.map(|v| Transfer::Srgb.decode(v as f64)));
    [l[0] as f32, l[1] as f32, l[2] as f32, 0.0]
}
fn is_hdr(s: ColorSpace) -> bool {
    matches!(s.tf, Transfer::Pq | Transfer::Hlg)
}

/// A picture as it is seen through a LUT (the scopes of a monitor that has one).
pub fn through(cmd: &mut Cmd, q: &Queue, src: &Source, lut: &Tex) -> Result<Source> {
    let k = kernel("vw_lut")?;
    let out = q.texture(src.tex.width(), src.tex.height(), fmt::RGBA32F);
    cmd.compute("viewer.lut", |e| {
        e.pipeline(&k);
        e.tex(0, &src.tex);
        e.tex(1, &out);
        e.tex(2, lut);
        e.dispatch(out.width() as usize, out.height() as usize);
    });
    Ok(Source { tex: out, ..src.clone() })
}
// ------------------------------------------------------------------ resampling
/// Lanczos-3 weights of one axis.
#[derive(Clone)]
struct Axis {
    key: [u32; 5],
    taps: usize,
    first: Buf,
    weight: Buf,
}
fn lanczos3(x: f64) -> f64 {
    let a = x.abs();
    if a < 1e-9 {
        return 1.0;
    }
    if a >= 3.0 {
        return 0.0;
    }
    let p = std::f64::consts::PI * x;
    3.0 * p.sin() * (p / 3.0).sin() / (p * p)
}
/// Per target pixel: first source texel and normalized weights.
fn axis_weights(src: u32, origin: f32, length: f32, start: i32, count: u32) -> (usize, Vec<i32>, Vec<f32>) {
    let ratio = src as f64 / length as f64;
    let f = ratio.max(1.0);
    let taps = (6.0 * f).ceil() as usize + 1;
    let (mut first, mut weight) = (Vec::with_capacity(count as usize), Vec::with_capacity(count as usize * taps));
    for i in 0..count {
        let c = ((start + i as i32) as f64 + 0.5 - origin as f64) * ratio;
        let k0 = (c - 3.0 * f).floor() as i32;
        let w: Vec<f64> = (0..taps).map(|k| lanczos3(((k0 + k as i32) as f64 + 0.5 - c) / f)).collect();
        let sum: f64 = w.iter().sum();
        first.push(k0);
        weight.extend(w.iter().map(|w| (w / sum) as f32));
    }
    (taps, first, weight)
}
/// Results that share a source line, and the memory a line may take.
const GROUP: u32 = 32;
const GROUP_MEMORY: usize = 32 << 10;
#[derive(Clone)]
struct Scaled {
    src: Tex,
    key: ([u32; 4], [i32; 4]),
    out: Tex,
}
#[derive(Default)]
struct Slot {
    scaled: Option<Scaled>,
    axes: [Option<Axis>; 2],
}
/// Keeps resampled pictures between frames; one per on-screen viewer. A picture is recognized by its texture: call `invalidate` after writing
/// new contents into a texture that was shown before.
#[derive(Default)]
pub struct Viewer {
    slots: [Slot; 2],
}
/// A picture ready to be drawn inside a pass.
pub struct Prepared {
    pso: RenderPso,
    u: VwU,
    t: [Tex; 2],
    raw: [Tex; 2],
    scissor: [u32; 4],
    levels: Vec<[f32; 4]>,
    lut: Tex,
}
impl Prepared {
    /// Sets its own pipeline and scissor. Pixels outside the picture are left alone.
    pub fn encode(&self, e: &mut RenderEnc) {
        if self.scissor[2] == 0 || self.scissor[3] == 0 {
            return;
        }
        e.pipeline(&self.pso);
        e.scissor(self.scissor[0], self.scissor[1], self.scissor[2], self.scissor[3]);
        e.vs(0, &[self.u]);
        e.fs(0, &[self.u]);
        e.fs(1, &self.levels);
        e.tex(0, &self.t[0]);
        e.tex(1, &self.t[1]);
        e.tex(2, &self.raw[0]);
        e.tex(3, &self.raw[1]);
        e.tex(4, &self.lut);
        e.draw(Prim::Strip, 4, 1);
    }
}
impl Viewer {
    pub fn new() -> Viewer {
        Viewer::default()
    }
    /// Forget resampled pictures.
    pub fn invalidate(&mut self) {
        *self = Viewer::default();
    }
    /// Resampled program picture of the last `prepare`, if it was minified.
    pub fn resampled(&self) -> Option<&Tex> {
        self.slots[0].scaled.as_ref().map(|s| &s.out)
    }
    /// Texture to sample and how, for one picture.
    fn resample(&mut self, slot: usize, cmd: &mut Cmd, q: &Queue, s: &Source, rect: [f32; 4], clip: [i32; 4], soft: bool) -> Result<(Tex, VwSrc)> {
        let (sw, sh) = (s.tex.width(), s.tex.height());
        let (kx, ky) = (rect[2] / sw as f32, rect[3] / sh as f32);
        let peak = s.rendering.peak.clamp(100.0, 10000.0);
        let gamma = hlg_gamma(peak as f64) as f32;
        let white = HDR_WHITE_NITS as f32;
        let (y, l) = (crate::scopes::luma_weights(s.space), s.space.gamut.luma());
        let f3 = |v: [f64; 3]| [v[0] as f32, v[1] as f32, v[2] as f32, 0.0];
        let mut u = VwSrc {
            map: [1.0 / kx, 1.0 / ky, -rect[0] / kx, -rect[1] / ky],
            size: [sw as f32, sh as f32, 1.0 / kx, 1.0 / ky],
            to_layer: Mat3::ID.msl(),
            tf: s.space.tf.into(),
            hdr: [peak / white, gamma - 1.0, if is_hdr(s.space) { peak / white } else { 0.0 }, 0.0],
            luma: f3(y),
            luma_lin: f3(l),
            mode: [1, 0, 0, 0],
        };
        let aligned = |v: f32| (v - v.round()).abs() < 1e-3;
        let one = (kx - 1.0).abs() < 1e-4 && (ky - 1.0).abs() < 1e-4 && aligned(rect[0]) && aligned(rect[1]);
        if one || (kx >= 3.999 && ky >= 3.999 && !soft) {
            u.mode[0] = 2;
            return Ok((s.tex.clone(), u));
        }
        if kx >= 0.9999 && ky >= 0.9999 {
            return Ok((s.tex.clone(), u));
        }
        // minification: separable Lanczos-3 over exactly the visible pixels
        u.mode[0] = 0;
        u.map = [1.0, 1.0, -clip[0] as f32, -clip[1] as f32];
        let key = (rect.map(f32::to_bits), clip);
        let sl = &self.slots[slot];
        if let Some(c) = sl.scaled.as_ref().filter(|c| c.src.ptr_eq(&s.tex) && c.key == key) {
            return Ok((c.out.clone(), u));
        }
        let out = self.scale(slot, cmd, q, &s.tex, rect, clip)?;
        self.slots[slot].scaled = Some(Scaled { src: s.tex.clone(), key, out: out.clone() });
        Ok((out, u))
    }
    /// The whole of a picture on so many pixels, at any scale; itself where it has them.
    pub(crate) fn scaled(&mut self, cmd: &mut Cmd, q: &Queue, src: &Tex, w: u32, h: u32) -> Result<Tex> {
        if (src.width(), src.height()) == (w, h) {
            return Ok(src.clone());
        }
        self.scale(0, cmd, q, src, [0.0, 0.0, w as f32, h as f32], [0, 0, w as i32, h as i32])
    }
    /// Separable Lanczos-3 of the pixels `clip` (left, top, right, bottom) of a target in which the picture lies at `rect`.
    fn scale(&mut self, slot: usize, cmd: &mut Cmd, q: &Queue, tex: &Tex, rect: [f32; 4], clip: [i32; 4]) -> Result<Tex> {
        let (sw, sh) = (tex.width(), tex.height());
        let (kx, ky) = (rect[2] / sw as f32, rect[3] / sh as f32);
        let sl = &mut self.slots[slot];
        let (cw, ch) = ((clip[2] - clip[0]) as u32, (clip[3] - clip[1]) as u32);
        let mut axis = |i: usize, src: u32, origin: f32, length: f32, start: i32, count: u32| -> Axis {
            let key = [src, origin.to_bits(), length.to_bits(), start as u32, count];
            match &sl.axes[i] {
                Some(a) if a.key == key => a.clone(),
                _ => {
                    let (taps, first, weight) = axis_weights(src, origin, length, start, count);
                    let a = Axis { key, taps, first: q.buffer_with(&first), weight: q.buffer_with(&weight) };
                    sl.axes[i] = Some(a.clone());
                    a
                }
            }
        };
        let h = axis(0, sw, rect[0], rect[2], clip[0], cw);
        let v = axis(1, sh, rect[1], rect[3], clip[1], ch);
        let mid = q.texture(cw, sh, fmt::RGBA16F);
        let out = q.texture(cw, ch, fmt::RGBA16F);
        for (src, dst, a, vert) in [(tex, &mid, &h, 0i32), (&mid, &out, &v, 1)] {
            let (along, across) = if vert == 1 { (dst.height(), dst.width()) } else { (dst.width(), dst.height()) };
            let texels = (GROUP as f32 * if vert == 1 { 1.0 / ky } else { 1.0 / kx }).ceil() as usize + a.taps + 1;
            let shared = texels * 8 <= GROUP_MEMORY;
            let k = kernel(if shared { "vw_scale_line" } else { "vw_scale" })?;
            cmd.compute("viewer.scale", |e| {
                e.pipeline(&k);
                e.tex(0, src);
                e.tex(1, dst);
                e.data(0, &[[a.taps as i32, vert, along as i32, 0]]);
                e.buf(1, &a.first);
                e.buf(2, &a.weight);
                if shared {
                    e.threadgroup_memory(0, texels * 8);
                    e.dispatch_groups(along.div_ceil(GROUP) as usize, across as usize, GROUP as usize, 1);
                } else {
                    e.dispatch(dst.width() as usize, dst.height() as usize);
                }
            });
        }
        Ok(out)
    }
    /// Record resampling and collect everything `Prepared::encode` needs for a target of this format and size.
    pub fn prepare(
        &mut self,
        cmd: &mut Cmd,
        q: &Queue,
        src: &Source,
        still: Option<&Source>,
        p: &ViewerParams,
        f: Fmt,
        target: [u32; 2],
    ) -> Result<Prepared> {
        ensure!(
            p.rect[2] > 0.0 && p.rect[3] > 0.0 && p.rect.iter().all(|v| v.is_finite()),
            "viewer rectangle must have a positive size, got {:?}",
            p.rect
        );
        let compare = if still.is_some() { p.compare } else { Compare::Off };
        let pt = p.scale_factor.clamp(0.5, 8.0);
        let r = p.rect;
        // where the two pictures land
        let mut rects = [r; 2];
        if let (Compare::SideBySide, Some(s)) = (compare, still) {
            let half = (r[2] - 8.0 * pt).max(2.0) * 0.5;
            for (o, (x, t)) in rects.iter_mut().zip([(r[0], &src.tex), (r[0] + r[2] - half, &s.tex)]) {
                *o = ViewerParams::fit((t.width(), t.height()), [x, r[1], half, r[3]], 1.0, [0.0; 2]);
            }
        }
        // whole target pixels touched by a picture, the clip and the target
        let lo = |a: f32, b: f32| (a.max(b) + 1e-3).floor().max(0.0) as i32;
        let hi = |a: f32, b: f32, m: u32| (a.min(b) - 1e-3).ceil().min(m as f32) as i32;
        let c = p.clip;
        let area = |r: [f32; 4]| {
            [lo(r[0], c[0]), lo(r[1], c[1]), hi(r[0] + r[2], c[0] + c[2], target[0]), hi(r[1] + r[3], c[1] + c[3], target[1])]
        };
        let hidden = |a: [i32; 4]| a[2] <= a[0] || a[3] <= a[1];
        let areas = rects.map(area);
        let clip = match (hidden(areas[0]), hidden(areas[1])) {
            (_, true) => areas[0],
            (true, false) => areas[1],
            _ => {
                let [a, b] = areas;
                [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]
            }
        };
        let empty = hidden(clip);
        let mut u: VwU = bytemuck::Zeroable::zeroed();
        let to = layer_gamut(p.screen.wide);
        let dummy = crate::fx::dummy2();
        let mut t = [dummy.clone(), dummy];
        u.a.mode[0] = 2;
        u.b.mode[0] = 2;
        if !hidden(areas[0]) {
            (t[0], u.a) = self.resample(0, cmd, q, src, rects[0], areas[0], p.soft)?;
            u.a.to_layer = src.space.gamut.to(to).msl();
        }
        match (still, compare) {
            (Some(s), c) if c != Compare::Off && !hidden(areas[1]) => {
                (t[1], u.b) = self.resample(1, cmd, q, s, rects[1], areas[1], p.soft)?;
                u.b.to_layer = s.space.gamut.to(to).msl();
            }
            _ => {
                u.b = u.a;
                self.slots[1] = Slot::default();
            }
        }
        let float = matches!(f, Fmt::RGBA16Float | Fmt::RGBA32Float);
        let headroom = p.screen.headroom.max(1.0);
        let lsb = match f {
            Fmt::BGR10A2Unorm | Fmt::RGB10A2Unorm => 1.0 / 1023.0,
            Fmt::RGBA16Unorm => 1.0 / 65535.0,
            _ => 1.0 / 255.0,
        };
        u.target = [1.0 / target[0] as f32, 1.0 / target[1] as f32, 1.0, 0.0];
        (u.rect, u.rect2) = (rects[0], rects[1]);
        u.clip = clip.map(|v| v as f32);
        let roll = p.hdr == HdrPreview::RollOff;
        u.out = [headroom, if float { 0.0 } else { 0.5 * lsb }, roll as u32 as f32, !float as u32 as f32];
        u.sel[0] = p.channel as u32;
        u.cmp[3] = pt;
        let line = if p.split_line { 0.5 * pt } else { 0.0 };
        match compare {
            Compare::Off => {}
            Compare::Wipe { at, angle, soft } => {
                u.sel[1] = 1;
                u.split = [r[0] + at[0] * r[2], r[1] + at[1] * r[3], soft.max(0.0) * r[3], line];
                let (s, c) = angle.to_radians().sin_cos();
                (u.target[2], u.target[3]) = (c, s);
            }
            Compare::SideBySide => {
                u.sel[1] = 2;
                u.split[0] = (r[0] + 0.5 * r[2]).round();
            }
            Compare::Checker { cell } => {
                u.sel[1] = 3;
                u.cmp[1] = cell.max(2.0);
            }
            Compare::Difference { gain } => {
                u.sel[1] = 4;
                u.cmp[0] = gain.max(0.0);
            }
            Compare::Mix { amount } => {
                u.sel[1] = 5;
                u.cmp[2] = amount.clamp(0.0, 1.0);
            }
            Compare::Matte { outside } => {
                u.sel[1] = 6;
                u.cmp[2] = outside.clamp(0.0, 1.0);
            }
            Compare::Film { amount } => {
                u.sel[1] = 6;
                u.cmp[2] = -amount.clamp(0.01, 1.0);
            }
        }
        if let Some(fc) = p.false_color {
            let (zones, on_light) = fc.zones_of(src.space, &src.rendering, p.camera);
            for (o, z) in u.zone.iter_mut().zip(&zones) {
                let c = z.rgb.map(|c| layer_color(c, p.screen.wide)).unwrap_or([0.0, 0.0, 0.0, 1.0]);
                *o = [[z.lo, z.hi, 0.0, 0.0], c];
            }
            u.misc[2] = zones.len().min(MAX_ZONES) as f32;
            u.misc[3] = on_light as u32 as f32;
        }
        if let Some(k) = p.peaking {
            u.peak = layer_color(k.color, p.screen.wide);
            u.peak[3] = 0.16 * (1.0 - k.sensitivity.clamp(0.0, 1.0)).powf(1.6) + 0.01;
            u.peak2[0] = if k.desaturate { 0.5 } else { 0.0 };
        }
        u.zebra = [p.zebra.high.unwrap_or(0.0), p.zebra.mid.map_or(0.0, |m| m[0]), p.zebra.mid.map_or(0.0, |m| m[1]), 0.0];
        let w = &p.warnings;
        if w.highlights || w.shadows || w.gamut.is_some() || w.illegal {
            let [crushed, clipped] = crate::scopes::limits(src.space, src.rendering.peak);
            u.warn = [if w.highlights { clipped } else { 0.0 }, if w.shadows { crushed } else { 0.0 }, w.gamut.is_some() as u32 as f32, if w.illegal { crate::scopes::ILLEGAL } else { 0.9 }];
            u.gamut = src.space.gamut.to(w.gamut.unwrap_or(src.space.gamut)).msl();
        }
        u.misc[1] = p.alpha_checker as u32 as f32;
        if let Some((aspect, opacity)) = p.mask {
            let m = aspect_rect(r[2] / r[3], aspect);
            u.mask = [m[0], m[1], m[0] + m[2], m[1] + m[3]];
            u.misc[0] = opacity.clamp(0.0, 1.0);
        }
        let scissor = if empty { [0; 4] } else { [clip[0] as u32, clip[1] as u32, (clip[2] - clip[0]) as u32, (clip[3] - clip[1]) as u32] };
        u.sel[2] = p.lut.is_some() as u32;
        let lut = p.lut.as_ref().map_or_else(|| crate::luts::LutStore::global().dummy(), |l| l.0.clone());
        let raw = [src.tex.clone(), still.map_or(&src.tex, |s| &s.tex).clone()];
        let levels = levels(p.video.as_deref(), p.screen.wide);
        let way = match () {
            _ if u.sel[1] == 1 && u.split[2] > 0.0 => Way::Soft,
            _ if u.sel[0] == Channel::Color as u32 && u.sel[1] == 0 && levels[0][0] == 0.0 => Way::One,
            _ => Way::Any,
        };
        Ok(Prepared { pso: pso(f, way)?, u, t, raw, scissor, levels, lut })
    }
    /// Prepare and draw over the existing contents of `target`.
    pub fn draw(&mut self, cmd: &mut Cmd, q: &Queue, src: &Source, still: Option<&Source>, p: &ViewerParams, target: &Tex) -> Result<()> {
        let d = self.prepare(cmd, q, src, still, p, target.format(), [target.width(), target.height()])?;
        cmd.render("viewer", &[Target::keep(target)], |e| d.encode(e));
        Ok(())
    }
}
