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
    let mut u: ProjU = bytemuck::Zeroable::zeroed();
    let n = maps.len().clamp(1, 9);
    for (o, m) in u.m.iter_mut().zip(maps) {
        *o = m.msl()
    }
    u.a[0] = n as f32;
    // (a little under what `fetch` takes for a reduction: the lengths are its own only up to their last bits)
    let plain = |m: &Mat3| m.0[6] == 0.0 && m.0[7] == 0.0 && m.0[8] == 1.0 && m.0[0].hypot(m.0[3]).max(m.0[1].hypot(m.0[4])) < 1.34;
    let pass = c.pass(&M, "ds_proj").modes(&[maps.iter().all(plain) as i32, edge as i32]).ins(&[t]).params(&[u]);
    if last { pass.out(t) } else { pass.within().like(t) }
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
        0 => (p.pct("amount"), turn + a),
        1 => (p.pct("amount"), turn),
        _ => (p.pct("amount") * turn.cos(), a),
    };
    if amount == 0.0 && !(kind == 3 && phase != 0.0) {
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
