//! Sampling of layers that do not lie pixel on pixel. The layer shader interpolates and reduces from the source itself (a cubic kernel, for
//! reductions as wide as they ask for, by a table of weights made here): code values, the brightness of video within the main lobe as light. Pictures
//! with straight alpha, transform motion blur and the Lanczos choice go through linear premultiplied light first, one axis at a time.
use crate::layer::{Planes, Prepared, Src, taps};
use crate::*;

pub(crate) static M: fx::Module = fx::Module::new("resample", &[include_str!("shaders/resample.metal")]);

/// A source in linear premultiplied light, resampled; still in the orientation of the source.
pub(crate) struct Linear {
    pub tex: Tex,
    pub second: Option<Tex>,
    /// Picture coordinates (0..1) -> texture coordinates: offset xy, scale zw.
    pub rect: [f32; 4],
    pub opaque: bool,
}
/// Positions of the resampled texels along an axis of the source: texel `i` lies at source pixel `a * (i + 0.5) + b`.
#[derive(Copy, Clone, Debug, PartialEq)]
struct Axis {
    n: u32,
    a: f64,
    b: f64,
}
impl Axis {
    /// `n` texels over `size` source pixels.
    fn over(size: f64, n: u32) -> Axis {
        Axis { n, a: size / n as f64, b: 0.0 }
    }
    /// Whether the texels are source pixels.
    fn exact(&self) -> bool {
        (self.a.abs() - 1.0).abs() * (self.n as f64) < 0.01
            && ((self.a * 0.5 + self.b - 0.5) - (self.a * 0.5 + self.b - 0.5).round()).abs() < 0.01
    }
    /// Offset and scale of picture coordinates of a picture `size` pixels long.
    fn rect(&self, size: f64) -> (f32, f32) {
        let k = 1.0 / (self.a * self.n as f64);
        ((-self.b * k) as f32, (size * k) as f32)
    }
}
/// How the layer shader samples a source that does not lie pixel on pixel.
pub(crate) struct Reading {
    pub taps: u32,
    /// Slope of the cubic kernel at 1; colour samples per axis.
    pub cubic: [f32; 2],
    /// Weights of a reduction (`table`); empty for anything else.
    pub table: Arc<[[f32; 2]]>,
}
impl Reading {
    pub fn new(taps: u32, slope: f32) -> Reading {
        Reading { taps, cubic: [slope, 1.0], table: Arc::new([]) }
    }
}
enum How {
    Direct(Reading),
    /// Through linear premultiplied light on another grid.
    Linear {
        axes: [Axis; 2],
        taps: u32,
    },
}
/// Choices of the clip's resize filter.
mod filter {
    pub const AUTO: i32 = 0;
    pub const BILINEAR: i32 = 1;
    pub const BICUBIC: i32 = 2;
    pub const LANCZOS: i32 = 3;
    pub const NEAREST: i32 = 4;
}
/// Table entries per unit of distance.
const STEPS: usize = 128;

fn catmull(x: f64) -> f64 {
    match x {
        x if x < 1.0 => 1.0 + x * x * (1.5 * x - 2.5),
        x if x < 2.0 => 2.0 + x * (-4.0 + x * (2.5 - 0.5 * x)),
        _ => 0.0,
    }
}
fn lanczos(x: f64) -> f64 {
    let sinc = |x: f64| if x < 1e-6 { 1.0 } else { (std::f64::consts::PI * x).sin() / (std::f64::consts::PI * x) };
    if x < 3.0 { sinc(x) * sinc(x / 3.0) } else { 0.0 }
}
/// Positions between two texels that have weights of their own (`PHASES` in layer.metal).
const PHASES: usize = 128;
/// Slope at 1 of the cubic kernel for `rate` source pixels per output pixel: Catmull-Rom for enlargements, where rings would show, sharper about
/// 1:1 and for reductions. It changes gradually so that nothing pops in a slow zoom.
fn slope(choice: i32, rate: f64) -> f64 {
    match choice {
        filter::BICUBIC => -0.5,
        _ => -0.5 - 0.1 * ((rate - SOFT) / (SHARP - SOFT)).clamp(0.0, 1.0) - 0.15 * ((rate - 1.0) / 0.5).clamp(0.0, 1.0),
    }
}
/// Source pixels per output pixel below which a picture is enlarged with Catmull-Rom, and above which with the sharper kernel.
const SOFT: f64 = 0.625;
const SHARP: f64 = 0.8;
/// Samples per quarter of an axis: lobes are `rate` texels wide, a sample takes two.
fn groups(rate: f64) -> usize {
    (rate.max(1.0).ceil() as usize).div_ceil(2).clamp(1, 4)
}
/// The samples of one axis for every phase: (offset from the texel at or before the point, weight), 4 g of them: negative lobe, the two halves of
/// the main lobe, negative lobe.
fn samples(choice: i32, rate: f64, g: usize) -> Vec<[f32; 2]> {
    // wider reductions than that are averaged by fewer samples than there are texels
    let scale = rate.clamp(1.0, 8.0);
    let a = slope(choice, rate);
    let kernel = |x: f64| match x.abs() {
        x if choice == filter::BILINEAR => (1.0 - x).max(0.0),
        x if x < 1.0 => ((a + 2.0) * x - (a + 3.0)) * x * x + 1.0,
        x if x < 2.0 => (((x - 5.0) * x + 8.0) * x - 4.0) * a,
        _ => 0.0,
    };
    let mut out = Vec::with_capacity(PHASES * 4 * g);
    for i in 0..PHASES {
        let f = (i as f64 + 0.5) / PHASES as f64;
        // texels outwards from the point, on either side: (offset, weight) in the main and in the negative lobe
        let mut row = vec![[0.0f64; 2]; 4 * g];
        for side in [-1i32, 1] {
            let mut lobes = [vec![], vec![]];
            for k in 0.. {
                let t = if side < 0 { -k } else { k + 1 };
                let d = (t as f64 - f).abs() / scale;
                if d >= 2.0 {
                    break;
                }
                lobes[(d >= 1.0) as usize].push((t as f64, kernel(d)));
            }
            for (n, lobe) in lobes.iter().enumerate() {
                for (p, pair) in lobe.chunks(2).enumerate().take(g) {
                    let w: f64 = pair.iter().map(|x| x.1).sum();
                    let at: f64 = if w.abs() > 1e-9 { pair.iter().map(|x| x.0 * x.1).sum::<f64>() / w } else { pair[0].0 };
                    // main lobe in the middle half, nearest first
                    let half = 2 * g;
                    let slot = n * g + p;
                    row[if side < 0 { half - 1 - slot } else { half + slot }] = [at, w]
                }
            }
        }
        let sum: f64 = row.iter().map(|r| r[1]).sum();
        out.extend(row.iter().map(|r| [r[0] as f32, (r[1] / sum) as f32]))
    }
    out
}
/// Weights of a reduction, of the texture's x axis and then of y. Made once per pair of rates: most clips keep theirs.
fn table(choice: i32, rate: [f64; 2]) -> (usize, Arc<[[f32; 2]]>) {
    type Key = (i32, [u64; 2]);
    static MADE: Mutex<Vec<(Key, Arc<[[f32; 2]]>)>> = Mutex::new(vec![]);
    let g = groups(rate[0]).max(groups(rate[1]));
    let key = (choice, rate.map(f64::to_bits));
    let mut made = MADE.lock();
    if let Some(i) = made.iter().position(|m| m.0 == key) {
        // the most recent ones last
        let m = made.remove(i);
        made.push(m.clone());
        return (g, m.1);
    }
    let t: Arc<[[f32; 2]]> = rate.iter().flat_map(|r| samples(choice, *r, g)).collect();
    made.push((key, t.clone()));
    if made.len() > 64 {
        made.remove(0);
    }
    (g, t)
}
/// Support and table of a kernel for `rate` source pixels per output pixel. The automatic choice is Lanczos for reductions and about 1:1, where
/// sharpness counts, and Catmull-Rom for enlargements, where rings would show; it changes gradually so that nothing pops in a slow zoom.
fn kernel(choice: i32, rate: f64) -> (f64, Arc<[f32]>) {
    let share = match choice {
        filter::BICUBIC => 0.0,
        filter::LANCZOS => 1.0,
        _ => {
            let t = ((rate - SOFT) / (SHARP - SOFT)).clamp(0.0, 1.0);
            t * t * (3.0 - 2.0 * t)
        }
    };
    let support = match choice {
        filter::BILINEAR => 1.0,
        _ if share > 0.0 => 3.0,
        _ => 2.0,
    };
    let make = || -> Arc<[f32]> {
        let value = |x: f64| if choice == filter::BILINEAR { (1.0 - x).max(0.0) } else { catmull(x) * (1.0 - share) + lanczos(x) * share };
        (0..=(support as usize * STEPS + 1)).map(|i| value(i as f64 / STEPS as f64) as f32).collect()
    };
    static FIXED: [OnceLock<Arc<[f32]>>; 3] = [const { OnceLock::new() }; 3];
    let table = match (choice, share) {
        (filter::BILINEAR, _) => FIXED[0].get_or_init(make).clone(),
        (_, 0.0) => FIXED[1].get_or_init(make).clone(),
        (_, 1.0) => FIXED[2].get_or_init(make).clone(),
        _ => make(),
    };
    (support, table)
}
/// Upright picture coordinates -> picture coordinates of the source (`orient` in layer.metal).
fn orientation(o: u32) -> Mat3 {
    let turn = match o & 3 {
        1 => Mat3([0., 1., 0., -1., 0., 1., 0., 0., 1.]),
        2 => Mat3([-1., 0., 1., 0., -1., 1., 0., 0., 1.]),
        3 => Mat3([0., -1., 1., 1., 0., 0., 0., 0., 1.]),
        _ => Mat3::ID,
    };
    // the stored picture is mirrored before it is turned: on the way back that comes last
    if o & 4 != 0 { Mat3([-1., 0., 1., 0., 1., 0., 0., 0., 1.]).mul(&turn) } else { turn }
}
fn how(plan: &Plan, l: &Layer, p: &Prepared) -> Option<How> {
    let (ow, oh) = (plan.opts.w, plan.opts.h);
    let (s, lt) = (schemas::clip_video(), l.local_t);
    let choice = l.clip.video.i(s, cv::FILTER, lt);
    let size = match &p.src {
        Src::Yuv(f) => [f.crop[2] as f64, f.crop[3] as f64],
        Src::Rgba { tex, of, .. } => of.map_or([tex.width() as f64, tex.height() as f64], |r| [r[2] as f64, r[3] as f64]),
        Src::Dst => return None,
    };
    if plan.opts.quality == Quality::Draft || choice == filter::NEAREST || size[0] < 2.0 || size[1] < 2.0 {
        return None;
    }
    // of a vector graphic: from where on, and how much of it, in its pixels
    let part = match &p.src {
        Src::Yuv(f) if f.layout == Layout::Rgba && ((f.planes[0].width() as f32) < f.crop[2] || (f.planes[0].height() as f32) < f.crop[3]) => {
            Some([-f.crop[0] as f64, -f.crop[1] as f64, f.planes[0].width() as f64, f.planes[0].height() as f64])
        }
        _ => None,
    };
    let straight = match &p.src {
        Src::Yuv(f) => layer::straight(f),
        Src::Rgba { premul, opaque, .. } => !premul && !opaque,
        Src::Dst => false,
    };
    let geo = geometry(&l.clip, lt, p.sw, p.sh, &plan.seq, ow, oh);
    let orient = layer::orientation_of(l, p);
    let steady = crate::steady::of(plan, l, p).and_then(|s| s.ok()).filter(|s| !s.rows.is_empty());
    let moving = layer::moves(plan, l, p, ow, oh);
    let bent = !pn_vision::lens::Model::of_clip(&l.clip, lt).is_none() || steady.is_some() || moving || geo.persp;
    // source pixels per output pixel of each axis of the source
    let shown = if orient & 1 == 1 { [geo.size.1, geo.size.0] } else { [geo.size.0, geo.size.1] };
    let (zoom, uneven) = steady.map_or((1.0, false), |s| (s.rate, s.persp));
    let rate = [0, 1].map(|i| size[i] / shown[i].max(1e-6) * zoom);
    let linear = straight || choice == filter::LANCZOS;
    if !bent && linear {
        // output pixel -> source pixel
        let m = Mat3::diag(size[0], size[1], 1.0).mul(&orientation(orient)).mul(&geo.inv);
        let m = m.0.map(|x| x / m.0[8]);
        let (w, h) = (ow as f64, oh as f64);
        let straightened = m[1].abs() * h < 0.01 && m[3].abs() * w < 0.01;
        let swapped = m[0].abs() * w < 0.01 && m[4].abs() * h < 0.01;
        if straightened || swapped {
            // the part of the frame the layer covers, and a pixel around it
            let lo = [geo.bounds[0], geo.bounds[1]].map(|x| (x.floor() - 1.0).max(0.0));
            let hi = [(geo.bounds[2].ceil() + 1.0).min(w), (geo.bounds[3].ceil() + 1.0).min(h)];
            let axis = |k: f64, off: f64, o: usize| Axis { n: (hi[o] - lo[o]).max(1.0) as u32, a: k, b: k * lo[o] + off };
            let axes = if straightened { [axis(m[0], m[2], 0), axis(m[4], m[5], 1)] } else { [axis(m[1], m[2], 1), axis(m[3], m[5], 0)] };
            if axes.iter().all(Axis::exact) || hi[0] <= lo[0] || hi[1] <= lo[1] {
                return None;
            }
            return Some(How::Linear { axes, taps: 1 });
        }
    }
    if !bent && pixel_on_pixel(&geo, orient, size, [ow, oh]) {
        return None;
    }
    let tilted = geo.persp || uneven;
    if linear || moving {
        // where the rate varies the layer shader reduces the rest, with as many taps as each place needs
        let axes = [0, 1].map(|i| {
            let r = if tilted { rate[i] / 4.0 } else { rate[i] };
            match part {
                // a part of it alone is there
                Some(p) => Axis { n: (p[i + 2] / r.max(1.0)).round().max(1.0) as u32, a: r.max(1.0), b: p[i] },
                None => Axis::over(size[i], (size[i] / r.max(1.0)).round().max(1.0) as u32),
            }
        });
        // with many samples a pixel it is worth decoding each texel once
        let taps = match choice {
            _ if moving => 1,
            _ if tilted => taps::ADAPTIVE,
            filter::LANCZOS => taps::LANCZOS,
            filter::BILINEAR => 1,
            _ => taps::BICUBIC,
        };
        return Some(How::Linear { axes, taps });
    }
    let most = rate[0].max(rate[1]);
    Some(How::Direct(if tilted {
        Reading::new(taps::ADAPTIVE, slope(choice, 1.0) as f32)
    } else if most > 1.0 || (most > LIGHT_FROM && matches!(p.src, Src::Yuv(_)) && choice == filter::AUTO) {
        // the reduction's weights also serve the first enlargements: they are cubic there, and their samples can be light
        let (g, table) = table(choice, rate);
        let share = smoothstep(LIGHT_FROM, LIGHT_TO, most);
        // colour is coarser than brightness
        let fine = match &p.src {
            Src::Yuv(f) => match f.layout {
                Layout::BiPlanar { chroma_w, chroma_h, .. } => (rate[0] / chroma_w as f64).max(rate[1] / chroma_h as f64),
                _ => 1.0,
            },
            _ => 1.0,
        };
        Reading {
            taps: taps::REDUCED + LIGHT * taps::LIGHT + g as u32,
            cubic: [share as f32, (fine / 1.6).ceil().clamp(1.0, 8.0) as f32],
            table,
        }
    } else if choice == filter::BILINEAR {
        Reading::new(1, 0.0)
    } else {
        Reading::new(taps::BICUBIC, slope(choice, most) as f32)
    }))
}
/// Average the brightness of video as light in reductions.
const LIGHT: u32 = 1;
/// Source pixels per output pixel from which on the brightness of video is interpolated as code values, and to which as light. A picture at 1:1 keeps
/// the light of its finest texture; interpolated code values lose some of it (2 to 3 per cent at 1.2 to 1.6 times, more of finer detail). Fading from one to
/// the other up to zoom 1.8 leaves no step at 1:1 and nothing to see where texture is coarser than that.
const LIGHT_FROM: f64 = 0.55;
const LIGHT_TO: f64 = 0.80;
fn smoothstep(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// The texels of the source lie on the pixels of the output.
fn pixel_on_pixel(geo: &Geometry, orient: u32, size: [f64; 2], out: [u32; 2]) -> bool {
    let m = Mat3::diag(size[0], size[1], 1.0).mul(&orientation(orient)).mul(&geo.inv);
    let m = m.0.map(|x| x / m.0[8]);
    let (w, h) = (out[0] as f64, out[1] as f64);
    let axis = |k: f64, off: f64, n: f64| Axis { n: n as u32, a: k, b: off }.exact();
    if m[1].abs() * h < 0.01 && m[3].abs() * w < 0.01 {
        axis(m[0], m[2], w) && axis(m[4], m[5], h)
    } else if m[0].abs() * w < 0.01 && m[4].abs() * h < 0.01 {
        axis(m[1], m[2], h) && axis(m[3], m[5], w)
    } else {
        false
    }
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct ResU {
    yuv: M3,
    yuv_off: [f32; 4],
    chroma: [f32; 4],
    rect: [i32; 4],
    grid: [f32; 4],
    info: [i32; 4],
    k: [f32; 12],
}
/// One source picture onto `axes`.
fn run(c: &mut fx::Ctx, src: &Planes, enc: ColorSpace, choice: i32, mut axes: [Axis; 2]) -> Result<Tex> {
    let tf: Tf = enc.tf.into();
    let (mut w, mut h) = (src.rect[2], src.rect[3]);
    // light is averaged exactly where it counts; while playing, a fraction of a huge source is enough
    let rate = axes[0].a.abs().min(axes[1].a.abs());
    let step = match c.quality() {
        Quality::Normal if src.alpha == 0 && rate >= 8.0 => 4,
        Quality::Normal if src.alpha == 0 && rate >= 4.0 => 2,
        _ => 1,
    };
    axes.iter_mut().for_each(|a| (a.a, a.b) = (a.a / step as f64, a.b / step as f64));
    (w, h) = (w / step, h / step);
    let modes = [src.kind as i32, tf.kind as i32, step];
    let mut u = ResU {
        yuv: src.yuv,
        yuv_off: src.yuv_off,
        chroma: src.chroma,
        rect: [src.rect[0], src.rect[1], w, h],
        grid: [0.0; 4],
        info: [0, src.alpha as i32, STEPS as i32, 0],
        k: Default::default(),
    };
    u.k[..tf.k.len()].copy_from_slice(&tf.k);
    let dummy = fx::dummy2();
    let ins: Vec<&Tex> = (0..3).map(|i| src.tex.get(i).unwrap_or(&dummy)).collect();
    if axes == [Axis::over(w as f64, w as u32), Axis::over(h as f64, h as u32)] {
        return c.pass(&M, "rs_copy").modes(&modes).ins(&ins).params(&[u]).at(w as u32, h as u32, fmt::RGBA16F);
    }
    let [x, y] = axes;
    let reach = |a: &Axis| {
        let (support, table) = kernel(choice, a.a.abs());
        (support * a.a.abs().max(1.0), table)
    };
    let ((rx, tx), (ry, ty)) = (reach(&x), reach(&y));
    // the source rows the second pass looks at
    let (p, q) = (y.a * 0.5 + y.b, y.a * (y.n as f64 - 0.5) + y.b);
    let first = ((p.min(q) - ry - 1.0).floor().max(0.0) as i32).min(h - 1);
    let last = ((p.max(q) + ry + 1.0).ceil() as i32).clamp(first, h - 1);
    u.grid = [x.a as f32, x.b as f32, rx as f32, 0.0];
    u.info[0] = first;
    let (n, rows) = (group(&x, rx), c.tex(x.n, (last - first + 1) as u32, fmt::RGBA16F));
    let pass = c.pass(&M, "rs_x").modes(&modes).ins(&ins).params(&[u]).data(&tx[..]).grid(fx::Grid::Groups(n * LINES));
    pass.dispatch(&[&rows], (x.n as usize).div_ceil(n), (rows.height() as usize).div_ceil(LINES))?;
    u.grid = [y.a as f32, y.b as f32, ry as f32, 0.0];
    let (n, out) = (group(&y, ry), c.tex(x.n, y.n, fmt::RGBA16F));
    let pass = c.pass(&M, "rs_y").ins(&[&rows]).params(&[u]).data(&ty[..]).grid(fx::Grid::Groups(n * LINES));
    pass.dispatch(&[&out], (x.n as usize).div_ceil(LINES), (y.n as usize).div_ceil(n))?;
    Ok(out)
}
/// Lines a thread group works on (`RS_LINES`).
const LINES: usize = 8;
/// Length of the runs a thread group makes: their sources fit into its memory (`RS_CACHE`).
fn group(a: &Axis, reach: f64) -> usize {
    [32, 16, 8, 4, 2, 1].into_iter().find(|n| *n as f64 * a.a.abs() + 2.0 * reach + 2.0 <= 128.0).unwrap_or(1)
}
/// Shaders of common cameras.
pub(crate) fn warm() -> Result<()> {
    let lib = M.lib()?;
    gpu().compute_pipeline(&lib, "rs_y", &[])?;
    for id in ["rec709", "nlog", "slog3-sgamut3cine", "dlogm", "dlog2", "applelog"] {
        let tf: Tf = space(id).tf.into();
        let modes = [0, tf.kind as i32, 1].map(Const::Int);
        let modes: Vec<(u32, Const)> = (0..).zip(modes).collect();
        for kernel in ["rs_x", "rs_copy"] {
            gpu().compute_pipeline(&lib, kernel, &modes)?;
        }
    }
    Ok(())
}
impl Renderer {
    /// Prepares the source of a layer for the layer shader unless its pixels are those of the output.
    pub(crate) fn resampled(&self, cmd: &mut Cmd, env: &Env, l: &Layer, p: Prepared, info: &mut RenderInfo) -> Result<Prepared> {
        let Some(how) = how(env.plan, l, &p) else { return Ok(p) };
        let choice = l.clip.video.i(schemas::clip_video(), cv::FILTER, l.local_t);
        let enc = layer::encoding(env.plan, l);
        let mut c = fx::Ctx::new(cmd, env, l.local_t, enc);
        Ok(match how {
            How::Direct(r) => Prepared { reading: Some(r), ..p },
            How::Linear { axes, taps } => {
                let src = Planes::of(l, &p.src);
                let second = p.second.as_ref().map(|(g, _)| Planes::of(l, &Src::Yuv(g.clone())));
                let size = [src.rect[2] as f64, src.rect[3] as f64];
                let tex = run(&mut c, &src, enc, choice, axes)?;
                info.passes += 2 + 2 * second.is_some() as u32;
                let second = second.map(|s| run(&mut c, &s, enc, choice, axes)).transpose()?;
                let ((ox, kx), (oy, ky)) = (axes[0].rect(size[0]), axes[1].rect(size[1]));
                let linear = Linear { tex, second, rect: [ox, oy, kx, ky], opaque: src.alpha == 0 };
                Prepared { linear: Some(linear), reading: Some(Reading::new(taps, slope(choice, 1.0) as f32)), ..p }
            }
        })
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    /// Kernels of neighbouring rates differ little, sum to one at every phase, and interpolate.
    #[test]
    fn kernels() {
        for choice in [0, filter::BILINEAR, filter::BICUBIC, filter::LANCZOS] {
            let mut last: Option<Vec<f32>> = None;
            for i in 0..200 {
                let (support, t) = kernel(choice, 0.4 + i as f64 * 0.005);
                let t = t.to_vec();
                assert!((t[0] - 1.0).abs() < 1e-6 && (1..support as usize).all(|k| t[k * STEPS].abs() < 1e-6), "{choice}: {:?}", t[STEPS]);
                for phase in 0..STEPS {
                    let sum: f32 =
                        (-3i32..=3).map(|k| *t.get((k * STEPS as i32 + phase as i32).unsigned_abs() as usize).unwrap_or(&0.0)).sum();
                    assert!((sum - 1.0).abs() < 0.02, "{choice} phase {phase}: {sum}");
                }
                if let Some(l) = last {
                    let d =
                        (0..t.len().max(l.len())).map(|k| (t.get(k).unwrap_or(&0.0) - l.get(k).unwrap_or(&0.0)).abs()).fold(0.0, f32::max);
                    assert!(d < 0.01, "{choice}: kernels jump by {d}");
                }
                last = Some(t)
            }
        }
    }
    /// Weights of every rate and phase: one in sum, mirrored, samples between the texels they stand for; the main lobe is what `fetch_reduced` takes
    /// for it.
    #[test]
    fn weights_are_kernels() {
        for choice in [0, filter::BILINEAR, filter::BICUBIC] {
            for i in 0..150 {
                let rate = 0.7 + i as f64 * 0.05;
                let g = groups(rate);
                let t = samples(choice, rate, g);
                assert_eq!(t.len(), PHASES * 4 * g);
                for p in 0..PHASES {
                    let (row, back) = (&t[p * 4 * g..][..4 * g], &t[(PHASES - 1 - p) * 4 * g..][..4 * g]);
                    assert!((row.iter().map(|x| x[1]).sum::<f32>() - 1.0).abs() < 1e-5, "{choice} {rate}");
                    for k in 0..4 * g {
                        let m = back[4 * g - 1 - k];
                        assert!(
                            (row[k][1] - m[1]).abs() < 1e-5 && (row[k][1].abs() < 1e-6 || (row[k][0] + m[0] - 1.0).abs() < 1e-4),
                            "{choice} {rate} phase {p} sample {k}"
                        );
                        let outer = k < g || k >= 3 * g;
                        assert!(
                            if outer { row[k][1] <= 1e-6 } else { row[k][1] >= -1e-6 },
                            "{choice} {rate} phase {p} sample {k}: {:?}",
                            row[k]
                        );
                    }
                    if g == 1 && rate >= 1.0 {
                        // four texels of the main lobe, two a sample
                        assert!((-1.0..=0.0).contains(&row[1][0]) && (1.0..=2.0).contains(&row[2][0]), "{rate}: {row:?}");
                    }
                }
            }
        }
    }
    #[test]
    fn orientations_match_the_shader() {
        let msl = |p: [f64; 2], o: u32| {
            let s = match o & 3 {
                1 => [p[1], 1.0 - p[0]],
                2 => [1.0 - p[0], 1.0 - p[1]],
                3 => [1.0 - p[1], p[0]],
                _ => p,
            };
            if o & 4 != 0 { [1.0 - s[0], s[1]] } else { s }
        };
        for o in 0..8 {
            let (a, b) = (orientation(o).apply([0.2, 0.7, 1.0]), msl([0.2, 0.7], o));
            assert!((a[0] - b[0]).abs() + (a[1] - b[1]).abs() < 1e-12, "{o}");
        }
    }
}
