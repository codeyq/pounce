//! Video scopes on the GPU. `analyze` accumulates one picture into shared counters (one compute pass for every scope and the statistics),
//! `Analysis::encode` / `draw` turn the counters into trace images, `graticule` returns the matching scales as resolution-independent data so
//! that the UI draws crisp lines and labels, `stats` returns the numbers behind the pictures.
//!
//! Waveforms have one bin per 10-bit code (128 codes of foot- and headroom); histograms are row sums of the waveform counters, so pictures and
//! numbers can never disagree.
use crate::text_ffi::Canvas;
use crate::*;
use pn_media::Image;
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

#[path = "scopes_graticule.rs"]
mod graticule;
pub use graticule::*;
#[path = "scopes_strip.rs"]
mod strip;
pub use strip::*;

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    /// Luma waveform.
    Waveform,
    /// R, G, B waveforms on top of each other.
    RgbOverlay,
    /// Luma waveform tinted with the chroma of the picture.
    ColorWaveform,
    /// Y, R, G, B side by side.
    YrgbParade,
    RgbParade,
    YcbcrParade,
    Vectorscope,
    /// Hue as direction, HLS saturation as radius.
    VectorscopeHls,
    Histogram,
    Cie1931,
    Cie1976,
}
pub const SCOPES: [Scope; 11] = [
    Scope::Waveform,
    Scope::RgbOverlay,
    Scope::ColorWaveform,
    Scope::YrgbParade,
    Scope::RgbParade,
    Scope::YcbcrParade,
    Scope::Vectorscope,
    Scope::VectorscopeHls,
    Scope::Histogram,
    Scope::Cie1931,
    Scope::Cie1976,
];
impl Scope {
    fn needs_wave(self) -> bool {
        !matches!(self, Scope::Vectorscope | Scope::VectorscopeHls | Scope::Cie1931 | Scope::Cie1976)
    }
    pub(crate) fn panes(self) -> usize {
        match self {
            Scope::YrgbParade => 4,
            Scope::RgbParade | Scope::YcbcrParade => 3,
            _ => 1,
        }
    }
}
/// The picture under the scopes: display-encoded, any readable texture format.
#[derive(Clone)]
pub struct Source {
    pub tex: Tex,
    pub space: ColorSpace,
    /// How scene light became this picture: rendering, the display it is made for, reference white (stop scales, scene-referred false color).
    pub rendering: Rendering,
}
#[derive(Clone, Debug, PartialEq, Default)]
pub struct AnalyzeOpts {
    /// Every n-th pixel in both directions; 0 = automatic (at most 1.6 M samples), 1 = every pixel (up to 8K; beyond it rows are left out).
    pub step: u32,
    /// Region of interest in fractions of the picture: x, y, w, h.
    pub roi: Option<[f32; 4]>,
    /// Pixels darker than this luma (code value) stay off the vectorscope.
    pub min_luma: Option<f32>,
    /// Every sample is the mean of 5 x 5 places around it (of a picture 1920 wide and less: its pixels): levels without the noise on them.
    pub low_pass: bool,
}
/// Scale of waveforms, parades and histograms.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scale {
    /// Percent, nits for PQ.
    #[default]
    Auto,
    Percent,
    /// Units of the signal between black (0, code 64) and white (100, code 940): no setup, as everywhere since video is digital.
    Ire,
    /// 10-bit video levels: 64 = black, 940 = white.
    Code10,
    /// 8-bit video levels: 16 = black, 235 = white.
    Code8,
    /// 10-bit data levels 0..1023.
    Full10,
    Nits,
    /// Scene stops around mid grey, through the inverse of the display rendering.
    Stops,
}
#[derive(Copy, Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ScopeStyle {
    /// Trace intensity, 0.1..8.
    pub intensity: f32,
    /// Channel colors in parades and overlays, hue in the vectorscope and the CIE diagram; off = neutral traces.
    pub colorize: bool,
    /// Target pixels per point.
    pub scale_factor: f32,
    /// Vectorscope magnification, 1..4.
    pub zoom: f32,
    /// Vectorscope without the 100 % targets.
    pub only_75: bool,
    /// Signal values at the bottom and top of waveforms and at the sides of histograms.
    pub range: [f32; 2],
    pub scale: Scale,
    /// Square-root histogram heights.
    pub sqrt_histogram: bool,
    /// Tinted diagram behind the CIE trace.
    pub cie_fill: bool,
    /// What lies outside of this gamut is red on the CIE diagrams.
    #[serde(skip)]
    pub gamut: Option<Gamut>,
}
impl Default for ScopeStyle {
    fn default() -> Self {
        ScopeStyle {
            intensity: 1.0,
            colorize: true,
            scale_factor: 1.0,
            zoom: 1.0,
            only_75: false,
            // codes 0 and 1023 of a video-range signal are −7.3 % and 109.5 %
            range: [-0.08, 1.095],
            scale: Scale::Auto,
            sqrt_histogram: true,
            cie_fill: false,
            gamut: None,
        }
    }
}

// ------------------------------------------------------------------ GPU mirrors
const COLS: u32 = 1024;
const ROWS: u32 = 1280;
const FOOT: i32 = 128;
const CODE: f64 = 1023.0;
const N: u32 = 1024;
const LIGHT: usize = 1024;
const SATURATION: usize = 256;
const AUTO_SAMPLES: f64 = 1_600_000.0;
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct ScU {
    roi: [u32; 4],
    grid: [u32; 4],
    luma: [f32; 4],
    chroma: [f32; 4],
    luma_lin: [f32; 4],
    cie: [f32; 4],
    to_xyz: M3,
    to_709: M3,
    to_p3: M3,
    tf: Tf,
    hdr: [f32; 4],
    limits: [f32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct ScD {
    target: [f32; 4],
    rect: [f32; 4],
    range: [f32; 4],
    norm: [f32; 4],
    dims: [u32; 4],
    view: [f32; 4],
    luma: [f32; 4],
    col: [[f32; 4]; 6],
}
const _: () = assert!(size_of::<ScU>() == 320 && size_of::<ScD>() == 208);
/// Linear light of a saturated trace: overlapping red, green and blue add up to white.
const TRACE: [[f32; 4]; 6] = [
    [0.7, 0.7, 0.7, 1.0],
    [0.8, 0.1, 0.1, 1.0],
    [0.1, 0.8, 0.1, 1.0],
    [0.1, 0.1, 0.8, 1.0],
    [0.14, 0.32, 0.85, 1.0],
    [0.85, 0.22, 0.30, 1.0],
];
/// Light per unit of density at intensity 1.
const DENSITY: f32 = 22.0;

fn lib() -> Result<Lib> {
    static S: OnceLock<String> = OnceLock::new();
    gpu().compile("scopes", S.get_or_init(|| format!("{}\n{}", pn_color::MSL, include_str!("shaders/scopes.metal"))))
}
fn kernel(name: &str, flags: &[(u32, Const)]) -> Result<ComputePso> {
    gpu().compute_pipeline(&lib()?, name, flags)
}
fn draw_pso(fs: &str, f: Fmt) -> Result<RenderPso> {
    gpu().render_pipeline(&lib()?, &PipelineDesc { vs: "sc_vs", fs, color: &[f], blend: Blend::Premul, constants: &[] })
}
/// Non-constant-luminance weights (kr, kg, kb) of the Y'CbCr matrix that belongs to an output space.
pub fn luma_weights(s: ColorSpace) -> [f64; 3] {
    let m = if s.gamut == Gamut::Rec2020 { rgb_to_yuv(9) } else { rgb_to_yuv(1) };
    m.row(0)
}
/// R'G'B' → (Y', Cb, Cr) with the same weights, chroma ±0.5.
pub fn ycbcr(s: ColorSpace, c: [f64; 3]) -> [f64; 3] {
    rgb_to_yuv(if s.gamut == Gamut::Rec2020 { 9 } else { 1 }).apply(c)
}

// ------------------------------------------------------------------ analysis
/// Counters of one picture. Cheap to clone; draw from it on the queue it was made on, read `stats` once the GPU is done.
#[derive(Clone)]
pub struct Analysis {
    pub space: ColorSpace,
    pub rendering: Rendering,
    wave: Option<Buf>,
    tint: Option<Buf>,
    chroma: bool,
    vec: Option<(Buf, Scope)>,
    cie: Option<(Buf, Scope)>,
    hist: Buf,
    top: Buf,
    nums: Buf,
    light: Buf,
    color: bool,
    cols: u32,
    per_col: [f32; 2],
    samples: f32,
    done: Arc<AtomicBool>,
}
fn cie_bins(uv: bool) -> f32 {
    if uv { N as f32 / 0.7 } else { N as f32 / 0.9 }
}
/// Record the accumulation of everything `want` needs (statistics included).
pub fn analyze(cmd: &mut Cmd, q: &Queue, src: &Source, want: &[Scope], o: &AnalyzeOpts) -> Result<Analysis> {
    record(cmd, q, src, want, o, false)
}
/// The kernel that looks at every pixel: waves, their chroma, vectors, CIE, light of HDR, tints, vectors of HLS, numbers of colour, without the noise.
fn accumulate(what: [bool; 9]) -> Result<ComputePso> {
    let c: Vec<(u32, Const)> = what.iter().enumerate().map(|(k, b)| (k as u32, Const::Bool(*b))).collect();
    kernel("sc_accumulate", &c)
}
fn record(cmd: &mut Cmd, q: &Queue, src: &Source, want: &[Scope], o: &AnalyzeOpts, color: bool) -> Result<Analysis> {
    let (w, h) = (src.tex.width(), src.tex.height());
    let r = o.roi.unwrap_or([0.0, 0.0, 1.0, 1.0]);
    ensure!(r.iter().all(|v| v.is_finite()) && r[2] > 0.0 && r[3] > 0.0, "region of interest must have a positive size, got {r:?}");
    let edge = |a: f32, n: u32| (a * n as f32).round().clamp(0.0, n as f32) as u32;
    let (x0, y0) = (edge(r[0], w).min(w - 1), edge(r[1], h).min(h - 1));
    let (rw, rh) = ((edge(r[0] + r[2], w)).max(x0 + 1) - x0, (edge(r[1] + r[3], h)).max(y0 + 1) - y0);
    let grid = |s: [u32; 2]| (rw.div_ceil(s[0]), rh.div_ceil(s[1]));
    let mut step = [o.step.max(1); 2];
    if o.step == 0 {
        // rows are thinned out before columns: waveforms need the horizontal resolution
        while {
            let (x, y) = grid(step);
            x as f64 * y as f64 > AUTO_SAMPLES
        } {
            let i = (step[1] > step[0]) as usize;
            step[1 - i] += 1;
        }
    }
    // 16-bit counters: a column must not be able to overflow one cell
    while {
        let (x, y) = grid(step);
        x.div_ceil(COLS) as u64 * y as u64 > 65535
    } {
        step[1] += 1;
    }
    let (sx, sy) = grid(step);
    let k = sx.div_ceil(COLS);
    let cols = sx.div_ceil(k);
    let (wave_on, chroma) = (want.iter().any(|s| s.needs_wave()) || want.is_empty(), want.contains(&Scope::YcbcrParade));
    let tint_on = want.contains(&Scope::ColorWaveform);
    let one = |a: Scope, b: Scope| -> Result<Option<Scope>> {
        ensure!(!(want.contains(&a) && want.contains(&b)), "{a:?} and {b:?} need separate analyses");
        Ok(want.iter().copied().find(|s| *s == a || *s == b))
    };
    let vec_on = one(Scope::Vectorscope, Scope::VectorscopeHls)?;
    let cie_on = one(Scope::Cie1931, Scope::Cie1976)?;
    let hdr = matches!(src.space.tf, Transfer::Pq | Transfer::Hlg);
    let cell = (COLS * ROWS * 4) as usize;
    let small = |n: usize| {
        let b = q.buffer(n);
        b.fill_zero();
        b
    };
    let a = Analysis {
        space: src.space,
        rendering: src.rendering,
        tint: tint_on.then(|| q.buffer(cell * 2)),
        wave: wave_on.then(|| q.buffer(cell * if chroma { 3 } else { 2 })),
        chroma,
        vec: vec_on.map(|k| (q.buffer((N * N * 4) as usize), k)),
        cie: cie_on.map(|k| (q.buffer((N * N * 4) as usize), k)),
        hist: small(ROWS as usize * 32),
        // one value and the 4-code bins of four channels
        top: small((4 + ROWS as usize) * 4),
        nums: small(80),
        light: small((LIGHT + SATURATION) * 4),
        color,
        cols,
        per_col: [(k * sy) as f32, ((sx - (cols - 1) * k) * sy) as f32],
        samples: sx as f32 * sy as f32,
        done: Arc::default(),
    };
    a.nums.write(0, &[i32::MAX, i32::MAX, i32::MAX, i32::MAX, i32::MIN, i32::MIN, i32::MIN, i32::MIN]);
    let kr = luma_weights(src.space);
    let (uv, lum) = (cie_on == Some(Scope::Cie1976), src.space.gamut.luma());
    let bins = cie_bins(uv);
    let gamma = hlg_gamma(src.rendering.peak.clamp(100.0, 10000.0) as f64);
    let u = ScU {
        roi: [x0, y0, rw, rh],
        grid: [sx, sy, step[0] | step[1] << 16, k],
        luma: [kr[0] as f32, kr[1] as f32, kr[2] as f32, 0.0],
        chroma: [(0.5 / (1.0 - kr[2])) as f32, (0.5 / (1.0 - kr[0])) as f32, o.min_luma.unwrap_or(-1e9), SKIN_ANGLE],
        luma_lin: [lum[0] as f32, lum[1] as f32, lum[2] as f32, 0.0],
        cie: [bins, bins, uv as u32 as f32, 0.002],
        to_xyz: src.space.gamut.to_xyz().msl(),
        to_709: src.space.gamut.to(Gamut::Rec709).msl(),
        to_p3: src.space.gamut.to(Gamut::P3D65).msl(),
        tf: src.space.tf.into(),
        hdr: [src.rendering.peak.clamp(100.0, 10000.0), (gamma - 1.0) as f32, HDR_WHITE_NITS as f32, (w as f32 / 1920.0).round().max(1.0)],
        limits: {
            let l = limits(src.space, src.rendering.peak);
            [l[0], l[1], 0.0, 0.0]
        },
    };
    let dummy = || small(16);
    let or = |b: Option<&Buf>| b.cloned().unwrap_or_else(dummy);
    let bound = [
        or(a.wave.as_ref()),
        or(a.vec.as_ref().map(|c| &c.0)),
        or(a.cie.as_ref().map(|c| &c.0)),
        a.nums.clone(),
        a.light.clone(),
        or(a.tint.as_ref()),
    ];
    let clear = kernel("sc_clear", &[])?;
    let acc = accumulate([wave_on, chroma, vec_on.is_some(), cie_on.is_some(), hdr, tint_on, vec_on == Some(Scope::VectorscopeHls), color, o.low_pass])?;
    let (red, norm) = (kernel("sc_reduce", &[])?, kernel("sc_norm", &[])?);
    cmd.compute("scopes.clear", |e| {
        e.pipeline(&clear);
        for b in [a.wave.as_ref(), a.vec.as_ref().map(|c| &c.0), a.cie.as_ref().map(|c| &c.0), a.tint.as_ref()].into_iter().flatten() {
            let n = (b.len() / 16) as u32;
            e.buf(0, b);
            e.data(1, &[n]);
            e.dispatch(4096, n.div_ceil(4096) as usize);
        }
    });
    cmd.compute("scopes.accumulate", |e| {
        e.pipeline(&acc);
        e.tex(0, &src.tex);
        e.data(0, &[u]);
        for (i, b) in bound.iter().enumerate() {
            e.buf(1 + i, b);
        }
        e.dispatch(sx as usize, sy as usize);
    });
    if let Some(w) = &a.wave {
        cmd.compute("scopes.reduce", |e| {
            e.pipeline(&red);
            e.buf(0, w);
            e.buf(1, &a.hist);
            e.data(3, &[[cols, if chroma { 3 } else { 2 }, 0u32, 0]]);
            e.dispatch(ROWS as usize, 1);
        });
        cmd.compute("scopes.norm", |e| {
            e.pipeline(&norm);
            e.buf(0, &a.hist);
            e.buf(1, &a.top);
            e.dispatch(1, 1);
        });
    }
    let done = a.done.clone();
    cmd.on_done(move |t| done.store(t.ok, Ordering::Release));
    Ok(a)
}

// ------------------------------------------------------------------ drawing
impl Analysis {
    fn uniforms(&self, kind: Scope, st: &ScopeStyle, target: [u32; 2], rect: [f32; 4]) -> ScD {
        let hls = kind == Scope::VectorscopeHls;
        let flags = st.colorize as u32 | (st.sqrt_histogram as u32) << 1 | (st.cie_fill as u32) << 2 | (hls as u32) << 3;
        let channels = match kind {
            Scope::Waveform => 1,
            Scope::ColorWaveform => 2,
            Scope::YrgbParade => 4,
            Scope::YcbcrParade => 6,
            _ => 3,
        };
        let k = luma_weights(self.space);
        let mut view = [vector_half_range(st.zoom), (0.5 / (1.0 - k[2])) as f32, (0.5 / (1.0 - k[0])) as f32, 0.0];
        let mut dims = [self.cols, kind.panes() as u32, channels, flags];
        let uv = kind == Scope::Cie1976;
        if uv || kind == Scope::Cie1931 {
            let v = CieView::new(uv, rect[2], rect[3]);
            view = [v.x0, v.y0, v.per_px, uv as u32 as f32];
            dims[2] = locus(uv).len() as u32;
        }
        let mut col = TRACE;
        let cie = uv || kind == Scope::Cie1931;
        if cie {
            col[4] = [0.0; 4]
        }
        if let (true, Some(g)) = (cie, st.gamut) {
            let (r, gr, b, _) = g.primaries();
            let at = |p: Xy| if uv { xy_to_uv([p.0 as f32, p.1 as f32]) } else { [p.0 as f32, p.1 as f32] };
            let [r, gr, b] = [r, gr, b].map(at);
            (col[3], col[4]) = ([r[0], r[1], gr[0], gr[1]], [b[0], b[1], 1.0, 0.0])
        }
        let pt = st.scale_factor.clamp(0.25, 8.0);
        ScD {
            target: [1.0 / target[0] as f32, 1.0 / target[1] as f32, pt.max(1.5), (PANE_GAP * pt).round().max(1.0)],
            rect,
            range: [st.range[0], st.range[1], DENSITY * st.intensity.clamp(0.01, 100.0), 0.0],
            norm: [self.per_col[0], self.per_col[1], self.samples, cie_bins(uv)],
            dims,
            view,
            luma: [k[0] as f32, k[1] as f32, k[2] as f32, 0.0],
            col,
        }
    }
    /// Draw a scope into `rect` (target pixels) of an open pass. Premultiplied over whatever is there; the pipeline blends.
    pub fn encode(&self, e: &mut RenderEnc, kind: Scope, st: &ScopeStyle, f: Fmt, target: [u32; 2], rect: [f32; 4]) -> Result<()> {
        ensure!(rect[2] >= 1.0 && rect[3] >= 1.0, "scope rectangle is empty");
        let u = self.uniforms(kind, st, target, rect);
        let missing = || format!("{kind:?} was not requested from scopes::analyze");
        match kind {
            Scope::Vectorscope | Scope::VectorscopeHls => {
                let (b, have) = self.vec.as_ref().with_context(missing)?;
                ensure!(*have == kind, "{}", missing());
                e.pipeline(&draw_pso("sc_vector_fs", f)?);
                e.fs_slice(1, &Slice::whole(b));
            }
            Scope::Cie1931 | Scope::Cie1976 => {
                let (b, have) = self.cie.as_ref().with_context(missing)?;
                ensure!(*have == kind, "{}", missing());
                e.pipeline(&draw_pso("sc_cie_fs", f)?);
                e.fs_slice(1, &Slice::whole(b));
                e.fs(2, &locus(kind == Scope::Cie1976));
            }
            Scope::Histogram => {
                self.wave.as_ref().with_context(missing)?;
                e.pipeline(&draw_pso("sc_hist_fs", f)?);
                e.fs_slice(1, &Slice::whole(&self.top));
            }
            _ => {
                let b = self.wave.as_ref().with_context(missing)?;
                ensure!(kind != Scope::YcbcrParade || self.chroma, "{}", missing());
                let tint = if kind == Scope::ColorWaveform { self.tint.as_ref().with_context(missing)? } else { b };
                e.pipeline(&draw_pso("sc_wave_fs", f)?);
                e.fs_slice(1, &Slice::whole(b));
                e.fs_slice(2, &Slice::whole(tint));
            }
        }
        e.vs(0, &[u]);
        e.fs(0, &[u]);
        e.draw(Prim::Strip, 4, 1);
        Ok(())
    }
    /// Scope as its own premultiplied RGBA16F texture on transparent black.
    pub fn draw(&self, cmd: &mut Cmd, q: &Queue, kind: Scope, st: &ScopeStyle, w: u32, h: u32) -> Result<Tex> {
        let t = q.texture(w.max(1), h.max(1), fmt::RGBA16F);
        let size = [t.width(), t.height()];
        cmd.render("scope", &[Target::clear(&t, [0.0; 4])], |e| {
            self.encode(e, kind, st, fmt::RGBA16F, size, [0.0, 0.0, size[0] as f32, size[1] as f32])
        })?;
        Ok(t)
    }
    /// Scales, targets and labels that belong to `encode`, for a plot of this size in points.
    pub fn graticule(&self, kind: Scope, st: &ScopeStyle, w: f32, h: f32) -> Graticule {
        graticule(kind, st, self.space, &self.rendering, w, h)
    }
}

// ------------------------------------------------------------------ numbers
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize)]
pub struct ChannelStats {
    /// Exact extremes of the sampled pixels.
    pub min: f32,
    pub max: f32,
    pub mean: f32,
    pub std: f32,
    pub p01: f32,
    pub p05: f32,
    pub p25: f32,
    pub median: f32,
    pub p75: f32,
    pub p95: f32,
    pub p99: f32,
    /// Share of pixels in or beyond the first and last of 256 histogram bins.
    pub clipped_low_pct: f32,
    pub clipped_high_pct: f32,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize)]
pub struct GamutStats {
    /// Pixels with any channel below 0 or above 1 (illegal in the output encoding).
    pub below_pct: f32,
    pub above_pct: f32,
    /// Pixels whose chromaticity leaves Rec.709 / P3-D65.
    pub outside_709_pct: f32,
    pub outside_p3_pct: f32,
    /// Pixels without any light in any channel, and with a channel at the top of the signal (HDR: at the display's peak): `limits`.
    pub crushed_pct: f32,
    pub clipped_pct: f32,
}
/// The codes up to which a pixel is crushed (its largest channel) and from which on it is clipped. HDR pictures clip at the peak they are made for.
pub fn limits(space: ColorSpace, peak: f32) -> [f32; 2] {
    let top = if matches!(space.tf, Transfer::Pq | Transfer::Hlg) { signal_of_nits(space, peak, peak as f64) as f32 } else { 1.0 };
    [0.0015, 0.9985 * top]
}
/// A channel is illegal that is this far below 0 or above 1 of the output's codes.
pub const ILLEGAL: f32 = 0.5 / CODE as f32;
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize)]
pub struct LightStats {
    /// Brightest pixel (max of R, G, B) and frame average light level, nits.
    pub max_nits: f32,
    pub average_nits: f32,
    pub p99_nits: f32,
    /// The white of the project in HDR, and the share that is more than half a per cent above it.
    pub white_nits: f32,
    pub above_reference_pct: f32,
}
#[derive(Copy, Clone, Debug, Default, PartialEq, Serialize)]
pub struct ColorStats {
    /// HSV saturation of the code values.
    pub saturation_mean: f32,
    pub saturation_p95: f32,
    /// Mean Cb and Cr (±0.5): the cast of the whole picture.
    pub cast_cb: f32,
    pub cast_cr: f32,
    /// Pixels within 25 degrees of the skin line, and how far off it they are on average (degrees, + = towards yellow).
    pub skin_pct: f32,
    pub skin_hue_error: Option<f32>,
}
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct ScopeStats {
    pub samples: u64,
    pub luma: ChannelStats,
    pub r: ChannelStats,
    pub g: ChannelStats,
    pub b: ChannelStats,
    pub gamut: GamutStats,
    /// From `measure` only.
    pub color: Option<ColorStats>,
    /// HDR outputs only.
    pub light: Option<LightStats>,
    /// 10-bit histogram, codes 0..=1023 of Y, R, G, B (out-of-range values in the end bins).
    #[serde(skip)]
    pub histogram: Vec<[u32; 4]>,
}
impl Analysis {
    pub fn is_ready(&self) -> bool {
        self.done.load(Ordering::Acquire)
    }
    /// Numbers of the analyzed picture; None until the GPU has finished (or when no waveform-type scope was requested).
    pub fn stats(&self) -> Option<ScopeStats> {
        if !self.is_ready() || self.wave.is_none() {
            return None;
        }
        let hist = self.hist.read::<[u32; 8]>(0, ROWS as usize);
        let nums = self.nums.read::<i32>(0, 18);
        let n = nums[8].max(0) as u64;
        if n == 0 {
            return None;
        }
        let ch = |c: usize| -> ChannelStats {
            let v = |row: usize| (row as i32 - FOOT) as f64 / CODE;
            let at = |q: f64| {
                let rank = (q * (n - 1) as f64).round() as u64;
                let mut acc = 0u64;
                for (i, h) in hist.iter().enumerate() {
                    acc += h[c] as u64;
                    if acc > rank {
                        return v(i) as f32;
                    }
                }
                v(ROWS as usize - 1) as f32
            };
            let sum = |f: &dyn Fn(usize) -> f64| hist.iter().enumerate().map(|(i, h)| f(i) * h[c] as f64).sum::<f64>() / n as f64;
            let mean = sum(&v);
            let pct = |r: std::ops::Range<usize>| hist[r].iter().map(|h| h[c] as u64).sum::<u64>() as f32 / n as f32 * 100.0;
            let foot = FOOT as usize;
            ChannelStats {
                min: nums[c] as f32 / 65536.0,
                max: nums[4 + c] as f32 / 65536.0,
                mean: mean as f32,
                std: sum(&|i| (v(i) - mean).powi(2)).sqrt() as f32,
                p01: at(0.01),
                p05: at(0.05),
                p25: at(0.25),
                median: at(0.5),
                p75: at(0.75),
                p95: at(0.95),
                p99: at(0.99),
                clipped_low_pct: pct(0..foot + 4),
                clipped_high_pct: pct(foot + 1020..ROWS as usize),
            }
        };
        let share = |i: usize| nums[i].max(0) as f32 / n as f32 * 100.0;
        let light = matches!(self.space.tf, Transfer::Pq | Transfer::Hlg).then(|| {
            let l = self.light.read::<u32>(0, LIGHT);
            let nits = |i: usize| pq_to_nits(i as f64 / CODE);
            let top = l.iter().rposition(|c| *c > 0).unwrap_or(0);
            let sum: f64 = l.iter().enumerate().map(|(i, c)| nits(i) * *c as f64).sum();
            let over: u64 = l.iter().enumerate().filter(|(i, _)| nits(*i) > self.rendering.white as f64 * 1.005).map(|(_, c)| *c as u64).sum();
            let rank = (0.99 * (n - 1) as f64) as u64;
            let mut acc = 0;
            let p99 = l
                .iter()
                .position(|c| {
                    acc += *c as u64;
                    acc > rank
                })
                .unwrap_or(top);
            LightStats {
                max_nits: nits(top) as f32,
                average_nits: (sum / n as f64) as f32,
                p99_nits: nits(p99) as f32,
                white_nits: self.rendering.white,
                above_reference_pct: over as f32 / n as f32 * 100.0,
            }
        });
        let color = self.color.then(|| {
            let sat = self.light.read::<u32>(LIGHT * 4, SATURATION);
            let v = |i: usize| i as f32 / (SATURATION - 1) as f32;
            let rank = (0.95 * (n - 1) as f64).round() as u64;
            let mut acc = 0;
            let p95 = sat.iter().position(|c| {
                acc += *c as u64;
                acc > rank
            });
            // chroma is linear in the channels, so are the means
            let (m, y) = (ycbcr(self.space, [ch(1).mean, ch(2).mean, ch(3).mean].map(f64::from)), nums[13].max(0));
            ColorStats {
                saturation_mean: sat.iter().enumerate().map(|(i, c)| v(i) as f64 * *c as f64).sum::<f64>() as f32 / n as f32,
                saturation_p95: v(p95.unwrap_or(0)),
                cast_cb: m[1] as f32,
                cast_cr: m[2] as f32,
                skin_pct: y as f32 / n as f32 * 100.0,
                skin_hue_error: (y > 0).then(|| ((nums[14] as f64 * 256.0 + nums[15] as f64) / 16.0 / y as f64) as f32),
            }
        });
        let mut histogram = vec![[0u32; 4]; 1024];
        for (i, h) in hist.iter().enumerate() {
            let k = (i as i32 - FOOT).clamp(0, 1023) as usize;
            for c in 0..4 {
                histogram[k][c] += h[c];
            }
        }
        Some(ScopeStats {
            samples: n,
            luma: ch(0),
            r: ch(1),
            g: ch(2),
            b: ch(3),
            gamut: GamutStats { below_pct: share(9), above_pct: share(10), outside_709_pct: share(11), outside_p3_pct: share(12), crushed_pct: share(16), clipped_pct: share(17) },
            color,
            light,
            histogram,
        })
    }
}
/// Synchronous numbers (MCP, tests).
pub fn measure(q: &Queue, src: &Source, o: &AnalyzeOpts) -> Result<ScopeStats> {
    let mut cmd = q.cmd("scopes.measure");
    let a = record(&mut cmd, q, src, &[Scope::Histogram], o, true)?;
    cmd.commit().wait()?;
    // the completion handler may still be running on Metal's thread
    a.done.store(true, Ordering::Release);
    a.stats().context("empty picture")
}
/// `measure` of a finished picture on the CPU (`Image::color_space` says what its values mean). `peak`: display it was made for, nits.
pub fn measure_image(q: &Queue, img: &Image, peak: f32) -> Result<ScopeStats> {
    measure_image_of(q, img, Rendering { drt: Drt::None, peak, ..Default::default() })
}
/// The same, of a picture that was made for this display and this white.
pub fn measure_image_of(q: &Queue, img: &Image, rendering: Rendering) -> Result<ScopeStats> {
    let space = find_space(&img.color_space).with_context(|| format!("unknown color space '{}' of a picture", img.color_space))?.space;
    let tex = q.texture_from(img.w, img.h, fmt::RGBA32F, bytemuck::cast_slice(&img.px));
    measure(q, &Source { tex, space, rendering }, &AnalyzeOpts::default())
}

// ------------------------------------------------------------------ finished pictures
/// Scope with graticule and labels baked in, sRGB, for MCP and reports. `w`×`h` includes the label margins.
pub fn render_to_image(q: &Queue, src: &Source, kind: Scope, st: &ScopeStyle, o: &AnalyzeOpts, w: u32, h: u32) -> Result<Image> {
    let k = (w.min(h) as f32 / 380.0).clamp(0.7, 3.0);
    let st = ScopeStyle { scale_factor: k, ..*st };
    let m = margins(kind).map(|v| (v * k).round());
    let (pw, ph) = (w as f32 - m[0] - m[2], h as f32 - m[1] - m[3]);
    ensure!(
        pw >= 32.0 && ph >= 32.0,
        "a {kind:?} image must be at least {:.0}×{:.0} pixels, got {w}×{h}",
        m[0] + m[2] + 32.0,
        m[1] + m[3] + 32.0
    );
    let mut cmd = q.cmd("scopes.image");
    let a = analyze(&mut cmd, q, src, &[kind], o)?;
    let t = a.draw(&mut cmd, q, kind, &st, pw as u32, ph as u32)?;
    cmd.commit().wait()?;
    let trace = read_image(q, &t, "srgb")?;
    let g = a.graticule(kind, &st, pw / k, ph / k);
    let mut c = Canvas::new(w, h, GROUND);
    c.draw(|p| g.paint(p, [m[0], m[1], pw, ph], k));
    // the trace adds its light to the graticule
    for (o, s) in trace.px.iter().enumerate() {
        let (x, y) = (o as u32 % pw as u32 + m[0] as u32, o as u32 / pw as u32 + m[1] as u32);
        let d = (y * w + x) as usize * 4;
        for i in 0..3 {
            c.px[d + i] = ((s[i] + c.px[d + i] as f32 / 255.0 * (1.0 - s[3])).clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    c.draw(|p| g.letter(p, [m[0], m[1], pw, ph], k));
    Ok(c.image())
}
/// `render_to_image` as PNG bytes.
pub fn render_png(q: &Queue, src: &Source, kind: Scope, st: &ScopeStyle, o: &AnalyzeOpts, w: u32, h: u32) -> Result<Vec<u8>> {
    pn_media::encode_image(&render_to_image(q, src, kind, st, o, w, h)?, pn_media::ImageFormat::Png8, 1.0)
}
/// Compile every pipeline ahead of first use.
/// With what the panel shows before anybody has chosen: a waveform or a parade, and a vectorscope when there is room for two; of SDR and of HDR.
pub fn warm(f: Fmt) -> Result<()> {
    for (vectors, hdr) in [(true, false), (false, false), (true, true), (false, true)] {
        accumulate([true, false, vectors, false, hdr, false, false, false, false])?;
    }
    for fs in ["sc_wave_fs", "sc_vector_fs", "sc_hist_fs", "sc_cie_fs"] {
        draw_pso(fs, f)?;
    }
    for k in ["sc_clear", "sc_reduce", "sc_norm"] {
        kernel(k, &[])?;
    }
    Ok(())
}
