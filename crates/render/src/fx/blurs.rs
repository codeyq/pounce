//! Blur and sharpening effects.
use super::blur::Edge;
use super::*;

pub(super) static M: Module = Module::new("fx.blurs", &[include_str!("blurs.metal")]);

fn edge(p: &P) -> Edge {
    Edge::from_choice(p.i("edge"))
}
pub(crate) fn gaussian(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let s = p.f("radius") * c.px * 0.5;
    let (sx, sy) = [(s, s), (s, 0.0), (0.0, s)][p.i("axis").clamp(0, 2) as usize];
    let [kx, ky] = axes(p);
    blur::gaussian_exact(c, t, sx * kx, sy * ky, edge(p))
}
/// Share of the strength along x and y.
fn axes(p: &P) -> [f32; 2] {
    [p.pct("horizontal"), p.pct("vertical")]
}
/// The mean over a rectangle, as often as it says.
pub(crate) fn boxed(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let len = p.f("radius") * c.px * 2.0;
    let [kx, ky] = axes(p);
    let mut cur = t.clone();
    for _ in 0..p.i("passes").max(1) {
        cur = path(c, &cur, Path::Line([1.0, 0.0], len * kx), edge(p))?;
        cur = path(c, &cur, Path::Line([0.0, 1.0], len * ky), edge(p))?;
    }
    Ok(cur)
}
#[derive(Copy, Clone)]
pub(crate) enum Path {
    /// Direction (unit vector) and length in px.
    Line([f32; 2], f32),
    /// Centre in px and arc in radians.
    Spin([f32; 2], f32),
    /// Centre in px and range of the natural logarithm of the scale.
    Zoom([f32; 2], f32),
}
/// Files: a path that is no longer than this (pixels) is integrated in one go, so that nothing is interpolated twice.
const WHOLE: f32 = 512.0;
/// Box average of linear light along a path, centred on every pixel; dense at any length (nested combs, in files up to `WHOLE` the integral itself).
pub(crate) fn path(c: &mut Ctx, t: &Tex, path: Path, edge: Edge) -> Result<Tex> {
    path_by_axis(c, t, path, edge, [1.0, 1.0], false)
}
/// The same with a share of its own along x and y for arcs (which become ellipses, and at 0 lines) and rays.
/// `last`: there is nothing to come behind it.
fn path_by_axis(c: &mut Ctx, t: &Tex, path: Path, edge: Edge, axes: [f32; 2], last: bool) -> Result<Tex> {
    if travel(path, t.width() as f32, t.height() as f32, axes) < LEAST {
        return Ok(t.clone());
    }
    let light = c.pass(&M, "bl_light").ins(&[t]).at(t.width(), t.height(), fmt::RGBA16F)?;
    average(c, light, path, edge, axes, last)
}
/// Shorter ways are not seen.
const LEAST: f32 = 0.2;
pub(crate) fn moves(path: Path, w: f32, h: f32) -> bool {
    travel(path, w, h, [1.0, 1.0]) >= LEAST
}
/// The same of a picture of light (half floats) that moves, as the last pass. The result has code values.
pub(crate) fn along(c: &mut Ctx, light: Tex, path: Path, edge: Edge) -> Result<Tex> {
    average(c, light, path, edge, [1.0, 1.0], true)
}
/// How far what moves furthest goes, in pixels.
fn travel(path: Path, w: f32, h: f32, [sx, sy]: [f32; 2]) -> f32 {
    let far = |q: [f32; 2]| q[0].max(w - q[0]).hypot(q[1].max(h - q[1]));
    match path {
        Path::Line(_, len) => len,
        Path::Spin(q, arc) => arc * far(q) * sx.max(sy),
        Path::Zoom(q, ln) => ln * far(q) * sx.max(sy),
    }
}
fn average(c: &mut Ctx, light: Tex, path: Path, edge: Edge, [sx, sy]: [f32; 2], last: bool) -> Result<Tex> {
    let end = |p: Pass| if last { p.out(&light) } else { p.within().like(&light) };
    let (w, h) = (light.width() as f32, light.height() as f32);
    let travel = travel(path, w, h, [sx, sy]);
    let (mode, v, range) = match path {
        Path::Line(d, len) => (0, d, len),
        Path::Spin(q, arc) => (1, q, arc),
        Path::Zoom(q, ln) => (2, q, ln),
    };
    if c.quality() == Quality::High && travel <= WHOLE {
        let u = [[v[0], v[1], range, 0.0], [0.0, 0.0, w, h], [sx, sy, (sx * sy).sqrt(), sx.max(sy)]];
        return end(c.pass(&M, "bl_whole").modes(&[mode, edge as i32, 1]).ins(&[&light]).u(&u));
    }
    let total = (travel / 1.15).ceil().max(2.0);
    let passes = if total <= 20.0 {
        1
    } else if total <= 400.0 {
        2
    } else {
        3
    };
    let n = total.powf(1.0 / passes as f32).ceil().clamp(2.0, 32.0);
    let mut cur = light.clone();
    let mut border = 0u32;
    for i in 0..passes {
        let part = n.powi(i + 1);
        let encodes = i == passes - 1;
        // as far as the finer ones reach; no texture is larger than 16384
        let room = 16384u32.saturating_sub(light.width().max(light.height())) / 2;
        let beyond = if encodes { 0 } else { ((travel / part * 0.55).ceil() as u32 + 2).min(room) };
        let modes = [mode, if i == 0 { edge as i32 } else { 0 }, encodes as i32];
        let u = [[v[0], v[1], range / part, n], [border as f32, beyond as f32, w, h], [sx, sy, (sx * sy).sqrt(), 0.0]];
        // how the picture is turned and enlarged at each step, which is the same for every pixel
        let steps: Vec<[f32; 4]> = (0..n as i32)
            .map(|i| {
                let x = (i as f32 - (n - 1.0) * 0.5) * u[0][2];
                let w = u[2][2];
                match mode {
                    1 => [(w * x).cos(), if w > 1e-4 { (w * x).sin() / w } else { x }, 0.0, 0.0],
                    2 => [(x * sx).exp(), (x * sy).exp(), 0.0, 0.0],
                    _ => [x, 0.0, 0.0, 0.0],
                }
            })
            .collect();
        let pass = c.pass(&M, "bl_path").modes(&modes).ins(&[&cur]).u(&u).data(&steps);
        cur = if encodes { end(pass)? } else { pass.at(light.width() + 2 * beyond, light.height() + 2 * beyond, fmt::RGBA16F)? };
        border = beyond;
    }
    Ok(cur)
}
fn center(p: &P, t: &Tex) -> [f32; 2] {
    let v = p.v("center");
    [v[0] * t.width() as f32, v[1] * t.height() as f32]
}
pub(crate) fn directional(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let a = p.rad("angle");
    let len = p.f("length") * c.px;
    path_by_axis(c, t, Path::Line([a.cos(), a.sin()], len), edge(p), [1.0, 1.0], true)
}
pub(crate) fn radial(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    path_by_axis(c, t, Path::Spin(center(p, t), p.rad("amount")), edge(p), axes(p), true)
}
pub(crate) fn zoom(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    path_by_axis(c, t, Path::Zoom(center(p, t), p.pct("amount") * 0.6), edge(p), axes(p), true)
}
pub(crate) struct Aperture {
    pub blades: i32,
    pub rotation: f32,
    /// 0 straight blades .. 1 round.
    pub curvature: f32,
    /// > 1: taller than wide.
    pub anamorphic: f32,
    /// 0..1: how much of the aperture the barrel hides at the corners of the frame.
    pub cat_eye: f32,
}
/// Taps (x, y, weight) of an aperture of `r` texels on a grid of `step` (1 or 2) texels. A bilinear tap between four texels averages them, so a
/// grid of 2 still sees every texel once; weights are the share of each cell inside the aperture.
/// `rims`: the fourth number says how far out in the aperture a tap lies, 1 at its rim (what is spread less has a smaller aperture of the same shape).
pub(crate) fn aperture(a: &Aperture, r: f32, step: i32, rims: bool) -> Vec<[f32; 4]> {
    let (sx, sy) = (r / a.anamorphic.max(0.05).sqrt(), r * a.anamorphic.max(0.05).sqrt());
    let bound = |th: f32| {
        if a.blades < 3 {
            return 1.0;
        }
        let seg = std::f32::consts::TAU / a.blades as f32;
        let x = (th - a.rotation).rem_euclid(seg) - seg * 0.5;
        let poly = (seg * 0.5).cos() / x.cos();
        poly + (1.0 - poly) * a.curvature
    };
    let inside = |x: f32, y: f32| {
        let (x, y) = (x / sx, y / sy);
        x.hypot(y) <= bound(y.atan2(x))
    };
    const SUB: i32 = 6;
    let (s, mid) = (step as f32, if step == 2 { 0.5 } else { 0.0 });
    let n = [sx, sy].map(|e| (e / s).ceil() as i32 + 1);
    let mut pts = vec![];
    for j in -n[1]..=n[1] {
        for i in -n[0]..=n[0] {
            let (x, y) = (i as f32 * s + mid, j as f32 * s + mid);
            let at = |k: i32| ((k as f32 + 0.5) / SUB as f32 - 0.5) * s;
            let hits = (0..SUB * SUB).filter(|k| inside(x + at(k % SUB), y + at(k / SUB))).count();
            if hits > 0 {
                let rim = if rims { (x / sx).hypot(y / sy) / bound((y / sy).atan2(x / sx)).max(1e-3) } else { 0.0 };
                pts.push([x, y, hits as f32, rim])
            }
        }
    }
    if pts.is_empty() {
        return vec![[0.0, 0.0, 1.0, 0.0]];
    }
    let sum: f32 = pts.iter().map(|p| p[2]).sum();
    pts.iter_mut().for_each(|p| p[2] /= sum);
    pts
}
/// Where a picture is sharp (a plane that is tilted, as one sees it): output px. From `half` on the aperture opens over `feather`, beyond it is whole.
#[derive(Copy, Clone)]
pub(crate) struct Focus {
    pub center: [f32; 2],
    /// Along the zone that is sharp.
    pub axis: [f32; 2],
    pub half: f32,
    pub feather: f32,
    pub ellipse: bool,
}
impl Focus {
    /// For a picture of 1 / `k` of the size.
    fn at(&self, k: f32) -> [[f32; 4]; 2] {
        [[self.center[0] / k, self.center[1] / k, self.axis[0], self.axis[1]], [self.half / k, (self.feather / k).max(1e-3), self.ellipse as u8 as f32, k]]
    }
}
/// Defocus by an aperture of `radius` px in linear light. `boost` raises highlights above `level` before blurring.
#[allow(clippy::too_many_arguments)]
pub(crate) fn lens(c: &mut Ctx, t: &Tex, radius: f32, a: &Aperture, boost: f32, level: light::Level, edge: Edge, focus: Option<Focus>) -> Result<Tex> {
    if radius < 0.3 && (boost <= 0.0 || focus.is_some()) {
        return Ok(t.clone());
    }
    let (w, h) = (t.width(), t.height());
    // the largest size at which looking at the whole aperture stays within the quality's number of taps
    let budget = [1.5e8f32, 6e8, 2.5e9][c.quality() as usize];
    let scaled = |k: u32| radius / (1u32 << k) as f32;
    let step = |r: f32| if r <= 4.0 { 1 } else { 2 };
    let work = |k: u32| (w * h) as f32 / 4f32.powi(k as i32) * std::f32::consts::PI * (scaled(k) / step(scaled(k)) as f32).powi(2);
    let k = (0..6).find(|k| work(*k) <= budget).unwrap_or(6);
    let modes = [0, edge as i32, 0, 0];
    // linear light at the working size (at least 1/4 in one step, then by pyramid)
    let first = k.min(2);
    let f = 1u32 << first;
    let u = [[f as f32, level.scale, boost, level.threshold]];
    let mut base = c.pass(&M, "bl_lens_prep").modes(&modes).ins(&[t]).u(&u).at(w.div_ceil(f), h.div_ceil(f), fmt::RGBA16F)?;
    for _ in first..k {
        base = blur::down2(c, &base)?
    }
    let r = scaled(k);
    let pts = aperture(a, r, step(r), false);
    let small = [pts.len() as f32, a.cat_eye * 1.1, a.anamorphic.max(0.05).sqrt() / r.max(0.3), 1.0 / (a.anamorphic.max(0.05).sqrt() * r.max(0.3))];
    let Some(f) = focus else {
        let out = c.pass(&M, "bl_lens").modes(&modes).ins(&[&base]).u(&[small]).data(&pts).like(&base)?;
        return c.pass(&M, "bl_encode_up").ins(&[&out]).u(&[[1.0 / (1u32 << k) as f32, 0.0, 0.0, 0.0]]).at(w, h, t.format());
    };
    // the aperture opens with the distance from the plane that is sharp; where it is hardly open the picture itself is taken, at its own size
    let [x, y] = f.at((1u32 << k) as f32);
    let out = c.pass(&M, "bl_lens_focus").modes(&modes).ins(&[&base]).u(&[small, x, y]).data(&pts).like(&base)?;
    let [x, y] = f.at(1.0);
    c.pass(&M, "bl_encode_focus").modes(&modes).ins(&[&out, t]).u(&[[1.0 / (1u32 << k) as f32, radius, (1u32 << k) as f32, 0.0], x, y]).at(w, h, t.format())
}
pub(crate) fn aperture_of(p: &P) -> Aperture {
    let cat_eye = if p.has("cat_eye") { p.pct("cat_eye") } else { 0.0 };
    Aperture { blades: p.i("blades"), rotation: p.rad("rotation"), curvature: p.pct("curvature"), anamorphic: p.f("anamorphic"), cat_eye }
}
pub(crate) fn lens_blur(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let a = aperture_of(p);
    let radius = p.f("radius") * c.px;
    let level = light::Level::of(c, p, "threshold");
    let h = t.height() as f32;
    let (m, turn) = (center(p, t), p.rad("angle"));
    let focus = (p.i("focus") > 0).then(|| Focus { center: m, axis: [turn.cos(), turn.sin()], half: p.f("width") * h * 0.5, feather: p.f("feather") * h, ellipse: p.i("focus") == 2 });
    lens(c, t, radius, &a, p.pct("boost") * 6.0, level, edge(p), focus)
}
pub(crate) fn tilt_shift(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width(), t.height());
    let radius = p.f("radius") * c.px;
    let sat = p.pct("saturation");
    if radius < 0.3 && sat == 0.0 {
        return Ok(t.clone());
    }
    let smax = (radius * 0.5).max(0.4);
    let half =
        c.pass(&M, "bl_lens_prep").modes(&[0; 4]).ins(&[t]).u(&[[2.0, 0.0, 0.0, 1.0]]).at(w.div_ceil(2), h.div_ceil(2), fmt::RGBA16F)?;
    let (mut lv, mut sig, mut inv) = (vec![], [0f32; 4], [0f32; 4]);
    for i in 0..4 {
        // the half-size picture already carries the box of getting there; a level read at half size adds its B-spline
        let s = smax / (1u32 << (3 - i)) as f32;
        let residual = |v: f32| ((s * s - v).max(0.0) / 4.0).sqrt();
        let s_half = if blur::pyr_level(residual(0.25)).0 > 0 { residual(0.25) } else { residual(0.25 + 4.0 / 3.0) };
        let (l, k) = blur::gaussian_low(c, &half, s_half)?;
        sig[i] = s.max(1.26);
        inv[i] = 0.5 / k;
        lv.push(l)
    }
    let (ctr, a) = (center(p, t), p.rad("angle"));
    let u = [
        [ctr[0], ctr[1], a.cos(), a.sin()],
        [p.f("width") * h as f32 * 0.5, p.f("feather") * h as f32, p.i("shape") as f32, sat],
        sig,
        inv,
    ];
    c.pass(&M, "bl_tilt").ins(&[t, &lv[0], &lv[1], &lv[2], &lv[3]]).u(&u).like(t)
}
pub(crate) fn soft_focus(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (amount, contrast) = (p.pct("amount"), p.pct("contrast"));
    if amount <= 0.0 && contrast == 0.0 {
        return Ok(t.clone());
    }
    let (w, h) = (t.width(), t.height());
    let half =
        c.pass(&M, "bl_lens_prep").modes(&[0; 4]).ins(&[t]).u(&[[2.0, 0.0, 0.0, 1.0]]).at(w.div_ceil(2), h.div_ceil(2), fmt::RGBA16F)?;
    let s = p.f("radius") * c.px * 0.25;
    let low = blur::multi_gaussian(c, &half, &[(s * 0.45, 0.45), (s, 0.55)])?;
    c.pass(&M, "bl_soft").ins(&[t, &low]).u(&[[amount, p.pct("highlights"), contrast, 0.5]]).like(t)
}
pub(crate) fn sharpen(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.pct("amount");
    if amount <= 0.0 {
        return Ok(t.clone());
    }
    let s = spatial::Sharpen {
        amount: amount * 1.2,
        sigma: 0.75 * c.px,
        coring: 0.001 + 0.02 * p.pct("noise_protect"),
        edges: 0.0,
        luma: true,
        alpha: true,
        rgb: [1.0; 3],
    };
    spatial::sharpen(c, t, &s)
}
pub(crate) fn unsharp_mask(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.pct("amount");
    if amount <= 0.0 {
        return Ok(t.clone());
    }
    let s = spatial::Sharpen {
        amount,
        sigma: p.f("radius") * c.px * 0.5,
        coring: 1e-4 + 0.12 * p.pct("threshold"),
        edges: p.pct("edges"),
        luma: p.on("luma"),
        alpha: true,
        rgb: [1.0; 3],
    };
    spatial::sharpen(c, t, &s)
}
