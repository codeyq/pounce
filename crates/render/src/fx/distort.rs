//! Geometric effects: lens distortion, aberration, projective moves, warps, reflections.
use super::blur::Edge;
use super::*;

pub(super) static M: Module = Module::new("fx.distort", &[include_str!("distort.metal")]);

fn center_px(p: &P, t: &Tex) -> [f32; 2] {
    let v = p.v("center");
    [v[0] * t.width() as f32, v[1] * t.height() as f32]
}
fn half_diagonal(t: &Tex) -> f32 {
    (t.width() as f32).hypot(t.height() as f32) * 0.5
}
pub(crate) fn lens_distortion(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (k1, k2, scale) = (p.pct("amount") * 0.6, p.pct("edge_amount") * 0.6, p.f("scale"));
    if k1 == 0.0 && k2 == 0.0 && scale == 1.0 {
        return Ok(t.clone());
    }
    let q = center_px(p, t);
    let u = [[q[0], q[1], 1.0 / half_diagonal(t), scale], [k1, k2, 0.0, 0.0]];
    c.pass(&M, "ds_lens").modes(&[0, p.i("edge")]).ins(&[t]).u(&u).out(t)
}
/// Where the middle of red lies in a spectrum of so many samples from -1 (red) to 1 (blue): the weights of `ds_ca`.
fn red_middle(taps: i32) -> f32 {
    if taps <= 3 {
        return 1.0;
    }
    let x = |i: i32| i as f32 / (taps - 1) as f32 * 2.0 - 1.0;
    let (s, n) = (0..taps).fold((0.0, 0.0), |(s, n), i| {
        let w = (-x(i) * 1.6 + 0.1).clamp(0.0, 1.0);
        (s - w * x(i), n + w)
    });
    s / n
}
pub(crate) fn chromatic_aberration(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let amount = p.f("amount") * c.px;
    if amount == 0.0 {
        return Ok(t.clone());
    }
    let (q, a) = (center_px(p, t), p.rad("angle"));
    // three clean channels while the shift is small, a continuous spectrum when bands would show
    let taps = if amount.abs() < 1.5 { 3 } else { (amount.abs() * 0.9).ceil().clamp(5.0, 17.0) as i32 | 1 };
    // the middle of what red is made of (blue on the other side) lies at the amount, however many samples its band of the spectrum has
    let reach = amount / red_middle(taps);
    let u = [[q[0], q[1], reach, p.pct("falloff")], [a.cos(), a.sin(), taps as f32, 1.0 / half_diagonal(t)]];
    c.pass(&M, "ds_ca").modes(&[p.i("mode"), 0]).ins(&[t]).u(&u).out(t)
}
/// Up to nine output-to-input homographies averaged in linear light.
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct ProjU {
    m: [M3; 9],
    a: [f32; 4],
}
/// `last`: there is nothing to come behind it.
pub(crate) fn projective(c: &mut Ctx, t: &Tex, maps: &[Mat3], edge: Edge, last: bool) -> Result<Tex> {
    let (u, plain) = maps_of(maps);
    let pass = c.pass(&M, "ds_proj").modes(&[plain as i32, edge as i32]).ins(&[t]).params(&[u]);
    if last { pass.out(t) } else { pass.within().like(t) }
}
fn maps_of(maps: &[Mat3]) -> (ProjU, bool) {
    let mut u: ProjU = bytemuck::Zeroable::zeroed();
    let n = maps.len().clamp(1, 9);
    for (o, m) in u.m.iter_mut().zip(maps) {
        *o = m.msl()
    }
    u.a[0] = n as f32;
    // (a little under what `fetch` takes for a reduction: the lengths are its own only up to their last bits)
    let plain = |m: &Mat3| m.0[6] == 0.0 && m.0[7] == 0.0 && m.0[8] == 1.0 && m.0[0].hypot(m.0[3]).max(m.0[1].hypot(m.0[4])) < 1.34;
    (u, maps.iter().all(plain))
}
/// A long way of the shutter: `fine` is a part of it, and what that has smeared is smeared over the parts of `coarse`. The picture between them is light.
pub(crate) fn projective_twice(c: &mut Ctx, t: &Tex, fine: &[Mat3], coarse: &[Mat3], edge: Edge) -> Result<Tex> {
    let ((f, plain), (g, as_well)) = (maps_of(fine), maps_of(coarse));
    if !(plain && as_well) || fine.len() < 2 {
        let near = projective(c, t, fine, edge, false)?;
        return projective(c, &near, coarse, edge, true);
    }
    let near = c.pass(&M, "ds_proj").modes(&[2, edge as i32]).ins(&[t]).params(&[f]).at(t.width(), t.height(), fmt::RGBA16F)?;
    c.pass(&M, "ds_proj").modes(&[3, edge as i32]).ins(&[&near]).params(&[g]).out(t)
}
/// Maps the unit square to a quad (top left, top right, bottom left, bottom right). None: degenerate.
pub(crate) fn square_to_quad(q: [[f64; 2]; 4]) -> Option<Mat3> {
    let [a, b, d, c] = q; // a top left, b top right, c bottom right, d bottom left
    let (dx1, dy1, dx2, dy2) = (b[0] - c[0], b[1] - c[1], d[0] - c[0], d[1] - c[1]);
    let (sx, sy) = (a[0] - b[0] + c[0] - d[0], a[1] - b[1] + c[1] - d[1]);
    let det = dx1 * dy2 - dx2 * dy1;
    if det.abs() < 1e-9 {
        return None;
    }
    let (g, h) = ((sx * dy2 - dx2 * sy) / det, (dx1 * sy - sx * dy1) / det);
    Some(Mat3([b[0] - a[0] + g * b[0], d[0] - a[0] + h * d[0], a[0], b[1] - a[1] + g * b[1], d[1] - a[1] + h * d[1], a[1], g, h, 1.0]))
}
/// Where a Corner Pin puts the places of the frame (parts of it). None: nothing of it is seen.
pub fn pinned(f: &Effect, lt: Time) -> Option<Mat3> {
    let s = schemas::video_fx("corner_pin")?;
    square_to_quad(["top_left", "top_right", "bottom_left", "bottom_right"].map(|k| {
        let v = f.params.value(s, k, lt);
        [v[0] as f64, v[1] as f64]
    }))
}
pub(crate) fn corner_pin(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (w, h) = (t.width() as f64, t.height() as f64);
    let quad = |p: &P| {
        ["top_left", "top_right", "bottom_left", "bottom_right"].map(|k| {
            let v = p.v(k);
            [v[0] as f64 * w, v[1] as f64 * h]
        })
    };
    let (soft, shutter) = (p.f("softness") * c.px, p.pct("motion_blur") as f64);
    let frame = c.env.plan.seq.rate.frame_dur().secs();
    // where the corners are while the shutter is open
    let n = if shutter > 0.0 && ["top_left", "top_right", "bottom_left", "bottom_right"].iter().any(|k| p.moves(k)) { 9 } else { 1 };
    let quads: Vec<_> = (0..n)
        .map(|i| {
            let at = if n > 1 { ((i as f64 + 0.5) / n as f64 - 0.5) * shutter * frame } else { 0.0 };
            quad(&p.at(p.time() + Time::from_secs(at)))
        })
        .collect();
    if soft <= 0.0 && quads.iter().all(|q| *q == [[0.0, 0.0], [w, 0.0], [0.0, h], [w, h]]) {
        return Ok(t.clone());
    }
    let maps: Vec<Mat3> = quads.iter().filter_map(|q| square_to_quad(*q)).map(|m| Mat3::diag(w, h, 1.0).mul(&m.inverse())).collect();
    if maps.is_empty() {
        return c.pass(&M, "ds_proj").modes(&[0, 3]).ins(&[t]).params(&[<ProjU as bytemuck::Zeroable>::zeroed()]).out(t);
    }
    if soft <= 0.0 {
        return projective(c, t, &maps, Edge::Transparent, true);
    }
    // the edge of the pinned picture is soft: so wide in the picture that is shown, not in the one that is pinned
    let mut u: ProjU = bytemuck::Zeroable::zeroed();
    for (o, m) in u.m.iter_mut().zip(&maps) {
        *o = m.msl()
    }
    u.a = [maps.len() as f32, soft, 0.0, 0.0];
    c.pass(&M, "ds_proj_soft").modes(&[0, Edge::Transparent as i32]).ins(&[t]).params(&[u]).out(t)
}
/// Smooth noise -1..1 over time; `rough` adds faster octaves.
fn wobble(t: f64, seed: u32, channel: u32, rough: f32) -> f32 {
    let value = |i: i64, k: u32| {
        let h = hash64(&[i.to_le_bytes().as_slice(), &seed.to_le_bytes(), &(channel * 16 + k).to_le_bytes()].concat(), 9);
        (h >> 40) as f32 / (1u64 << 24) as f32 * 2.0 - 1.0
    };
    let smooth = |x: f64, k: u32| {
        let (i, f) = (x.floor(), (x - x.floor()) as f32);
        // Catmull-Rom through random values: continuous velocity, no repetition
        let v: [f32; 4] = std::array::from_fn(|n| value(i as i64 + n as i64 - 1, k));
        v[1] + 0.5 * f * (v[2] - v[0] + f * (2.0 * v[0] - 5.0 * v[1] + 4.0 * v[2] - v[3] + f * (3.0 * (v[1] - v[2]) + v[3] - v[0])))
    };
    let (mut s, mut a, mut n) = (0.0, 1.0, 0.0);
    for k in 0..4u32 {
        s += smooth(t * 2f64.powi(k as i32) + k as f64 * 31.7, k) * a;
        n += a;
        a *= rough * 0.8;
    }
    s / n
}
pub(crate) fn camera_shake(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (amount, rot, zoom) = (p.f("amount") * c.px, p.rad("rotation"), p.pct("zoom"));
    if amount <= 0.0 && rot <= 0.0 && zoom <= 0.0 {
        return Ok(t.clone());
    }
    let (w, h) = (t.width() as f64, t.height() as f64);
    let (freq, rough, seed) = (p.f("frequency") as f64, p.pct("roughness"), p.i("seed").max(0) as u32);
    let frame = c.env.plan.seq.rate.frame_dur().secs();
    let blur = p.pct("motion_blur") as f64;
    let n = if blur > 0.0 { 9 } else { 1 };
    let tr = |x: f64, y: f64| Mat3([1., 0., x, 0., 1., y, 0., 0., 1.]);
    let maps: Vec<Mat3> = (0..n)
        .map(|i| {
            let time = c.t.secs() + if n > 1 { (i as f64 / (n - 1) as f64 - 0.5) * blur * frame } else { 0.0 };
            let x = |k: u32| wobble(time * freq, seed, k, rough);
            let a = (x(2) * rot) as f64;
            let z = 1.0 / (1.0 + (x(3) * zoom) as f64).max(0.05);
            let m = Mat3([a.cos() * z, a.sin() * z, 0., -a.sin() * z, a.cos() * z, 0., 0., 0., 1.]);
            tr(w * 0.5, h * 0.5).mul(&m).mul(&tr(-w * 0.5 - (x(0) * amount) as f64, -h * 0.5 - (x(1) * amount) as f64))
        })
        .collect();
    projective(c, t, &maps, Edge::from_choice(p.i("edge")), true)
}
pub(crate) fn warp(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (kind, a, turn) = (p.i("type"), p.rad("angle"), p.f("speed") * c.secs() * std::f32::consts::TAU);
    // ripples and waves travel, the other shapes breathe
    let (amount, phase) = match kind {
        // (its angle is the side that it is pressed from)
        5 => (p.pct("amount") * turn.cos(), 0.0),
        0 => (p.pct("amount"), turn + a),
        1 => (p.pct("amount"), turn),
        _ => (p.pct("amount") * turn.cos(), a),
    };
    if amount == 0.0 && !(matches!(kind, 3 | 6) && phase != 0.0) {
        return Ok(t.clone());
    }
    let (q, h) = (center_px(p, t), t.height() as f32);
    let u = [[q[0], q[1], amount, p.f("radius") * h], [p.f("frequency"), phase, a.cos(), a.sin()], [h, 0.0, 0.0, 0.0]];
    c.pass(&M, "ds_warp").modes(&[kind, Edge::Mirror as i32]).ins(&[t]).u(&u).out(t)
}
pub(crate) fn mirror(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let (q, a) = (center_px(p, t), p.rad("angle"));
    c.pass(&M, "ds_mirror").modes(&[p.i("mode"), Edge::Mirror as i32]).ins(&[t]).u(&[[q[0], q[1], a.cos(), a.sin()]]).out(t)
}
pub(crate) fn kaleidoscope(c: &mut Ctx, p: &P, t: &Tex) -> Result<Tex> {
    let q = center_px(p, t);
    let u = [[q[0], q[1], p.i("segments").max(2) as f32, p.rad("angle")], [p.rad("spin"), 1.0 / p.f("zoom").max(0.01), 0.0, 0.0]];
    c.pass(&M, "ds_kaleido").modes(&[0, Edge::Mirror as i32]).ins(&[t]).u(&u).out(t)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;
    const W: usize = 480;
    const H: usize = 270;
    /// A picture with edges, gradients, fine noise and points of light, drawn by `f`, as it comes out.
    fn drawn(f: impl FnOnce(&mut Ctx, &Tex) -> Result<Tex>) -> Vec<f32> {
        let q = &gpu().main;
        let mut p = Project::default();
        let s = p.add_sequence(Sequence { width: W as u32, height: H as u32, ..Default::default() });
        let p = Arc::new(p);
        let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts::new(W as u32, H as u32));
        let none = |_: &Need| None;
        let env = Env { plan: &plan, frames: &none, q, below: None };
        let mut x = 7u32;
        let mut noise = || {
            x = x.wrapping_mul(1664525).wrapping_add(1013904223);
            (x >> 20) as f32 / 4096.0
        };
        let px: Vec<half::f16> = (0..W * H)
            .flat_map(|i| {
                let (u, v) = ((i % W) as f32 / W as f32, (i / W) as f32 / H as f32);
                let edge = if (u * 6.0).fract() < 0.5 { 0.75 } else { 0.12 };
                let c = match (v * 4.0) as u32 {
                    0 => [edge, edge * 0.8, 0.3],
                    1 => [u, 1.0 - u, v],
                    2 => [0.2 + 0.5 * noise(), 0.4, 0.2 + 0.3 * noise()],
                    _ if i % 611 == 0 => [1.0, 1.0, 0.9],
                    _ => [0.05, 0.06, 0.08],
                };
                [c[0], c[1], c[2], 1.0].map(half::f16::from_f32)
            })
            .collect();
        let t = q.texture_from(W as u32, H as u32, fmt::RGBA16F, bytemuck::cast_slice(&px));
        let mut cmd = q.cmd("shutter");
        let out = f(&mut Ctx::new(&mut cmd, &env, Time::ZERO, space("rec709")), &t).unwrap();
        let b = q.buffer(W * H * 8);
        cmd.copy_to_buffer(&out, &b);
        cmd.commit().wait().unwrap();
        b.read::<half::f16>(0, W * H * 4).into_iter().map(|v| v.to_f32()).collect()
    }
    /// The second way of a long shutter adds up light that was sampled plainly, at a fifth of the work: a picture that is smeared already is the same on the
    /// whole as by the curves of the first way. (The most that differs are lamps of one pixel, whose streaks are a little wider.)
    #[test]
    fn a_long_shutter_in_light() {
        let turn = |dx: f64, dy: f64, a: f64| {
            let (s, c) = a.sin_cos();
            let (x, y) = (W as f64 / 2.0, H as f64 / 2.0);
            Mat3([c, -s, x - c * (x + dx) + s * (y + dy), s, c, y - s * (x + dx) - c * (y + dy), 0.0, 0.0, 1.0])
        };
        let mut worst = (0.0f32, 0.0f32);
        for (dx, dy, a) in [(24.0, 6.0, 0.02), (-9.0, 21.0, -0.03), (60.0, -3.0, 0.0)] {
            let parts = |n: usize, k: f64| -> Vec<Mat3> { (0..n).map(|i| ((i as f64 + 0.5) / n as f64 - 0.5) * k).map(|x| turn(dx * x, dy * x, a * x)).collect() };
            let (fine, coarse) = (parts(9, 1.0 / 9.0), parts(9, 1.0));
            let was = drawn(|c, t| {
                let near = projective(c, t, &fine, Edge::Mirror, false)?;
                projective(c, &near, &coarse, Edge::Mirror, true)
            });
            let is = drawn(|c, t| projective_twice(c, t, &fine, &coarse, Edge::Mirror));
            let d: Vec<f32> = was.iter().zip(&is).map(|(a, b)| (a - b).abs()).collect();
            let (mean, most) = (d.iter().sum::<f32>() / d.len() as f32, d.iter().copied().fold(0.0, f32::max));
            println!("{dx} {dy}: mean {mean:.5}, most {most:.5}");
            worst = (worst.0.max(mean), worst.1.max(most));
        }
        assert!(worst.0 < 0.002 && worst.1 < 0.2, "{worst:?}");
    }
}
