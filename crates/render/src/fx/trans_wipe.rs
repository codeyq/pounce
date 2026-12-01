//! Wipes, irises, bands and gradients: one kernel, one field per kind.
use super::transitions::{self, Course};
use super::*;
use std::f32::consts::PI;

pub(super) static M: Module = Module::new("fx.trans_wipe", &[include_str!("trans_wipe.metal")]);

pub(super) fn wipe(c: &mut Ctx, kind: &str, v: &P, a: &Tex, b: &Tex, matte: Option<&Tex>, course: &Course) -> Result<Tex> {
    let (w, h) = (a.width() as f32, a.height() as f32);
    let p = course.at();
    let soft = v.pct("softness");
    let rotate = |id: &str| {
        let t = v.rad(id);
        [t.cos(), t.sin()]
    };
    let middle = || {
        let q = v.v("center");
        [q[0] * w, q[1] * h]
    };
    let (mut ua, mut ub) = ([0.0f32; 4], [0.0f32; 4]);
    let (mut mode, mut shape, mut s) = (kind_mode(kind, v), 0, soft * 0.5);
    // field units per pixel where that is the same everywhere: then a border comes from outside and leaves to the outside
    let mut even = None;
    let reverse = matches!(kind, "iris" | "barn_door" | "x_wipe") && v.on("reverse");
    match kind {
        "wipe" | "barn_door" => {
            let d = rotate("angle");
            let extent = d[0].abs() * w + d[1].abs() * h;
            let len = if kind == "barn_door" { extent * 0.5 } else { extent };
            // how far the doors get while the shutter is open
            let open = if kind == "barn_door" { v.pct("motion_blur") * 0.5 } else { 0.0 };
            ua = [d[0], d[1], len, course.near(open) - course.near(-open)];
            even = Some(1.0 / len);
        }
        "iris" => {
            shape = v.i("shape");
            let q = middle();
            let r = rotate("rotation");
            ua = [q[0], q[1], iris_reach(shape, q, r, w, h), 0.0];
            ub = [r[0], r[1], 0.0, 0.0];
        }
        "clock_wipe" => {
            let q = middle();
            ua = [q[0], q[1], v.i("blades").max(1) as f32, if v.on("clockwise") { 0.0 } else { 1.0 }];
            ub = [v.f("angle") / 360.0 * if v.on("clockwise") { 1.0 } else { -1.0 }, 0.0, 0.0, 0.0];
            s = soft * 0.25;
        }
        "bands" => {
            let d = rotate("angle");
            ua = [d[0], d[1], d[0].abs() * w + d[1].abs() * h, d[1].abs() * w + d[0].abs() * h];
            ub = [v.i("count").max(1) as f32, 0.0, 0.0, 0.0];
        }
        "matte_wipe" => {
            s = soft;
            match matte {
                Some(_) => {
                    let (lo, hi) = (v.pct("low"), v.pct("high"));
                    // levels the wrong way round are a picture turned round
                    let k = if (hi - lo).abs() < 1e-3 { 1e3 } else { 1.0 / (hi - lo) };
                    ub = [lo, k, v.f("invert"), 0.0];
                }
                None => {
                    mode = 0;
                    ua = [1.0, 0.0, w, 0.0];
                    even = Some(1.0 / w);
                }
            }
        }
        "x_wipe" => {
            let d = rotate("angle");
            // the frame's sides are further out than 1 along the axes of an X that is turned
            let reach = |x: f32, y: f32| {
                let (x, y) = (x * w * 0.5, y * h * 0.5);
                (((x * d[0] + y * d[1]) / (w * 0.5)).abs() - ((y * d[0] - x * d[1]) / (h * 0.5)).abs()).abs()
            };
            let side = |i: i32| i as f32 / 256.0 - 1.0;
            let most = (0..=512).map(|i| reach(1.0, side(i)).max(reach(side(i), 1.0))).fold(0f32, f32::max);
            ua = [d[0], d[1], 1.0 / most, 0.0];
            even = Some((2.0 / w).hypot(2.0 / h) / most)
        }
        "spiral_wipe" => {
            let q = middle();
            let far = q[0].max(w - q[0]).hypot(q[1].max(h - q[1]));
            ua = [q[0], q[1], far, if v.on("clockwise") { 0.0 } else { 1.0 }];
            ub = [v.f("turns"), v.f("angle") / 360.0 * if v.on("clockwise") { 1.0 } else { -1.0 }, 0.0, 0.0];
        }
        _ => {
            shape = v.i("pattern");
            s = soft * 0.8;
            ub = [(v.pct("scale")).max(0.01), v.f("invert"), 0.5, 0.0];
        }
    }
    let mut border = v.f("border") * c.px;
    let outside = match even {
        Some(g) => border * g,
        None => {
            // elsewhere it grows out of nothing and shrinks to nothing
            let near = |x: f32| (x / 0.06).clamp(0.0, 1.0);
            border *= near(p) * near(1.0 - p);
            0.0
        }
    };
    let edge = -(s + outside) * 0.5 + p * (1.0 + s + outside);
    let u = [[edge, s, w, h], ua, ub, [border, course.seed, reverse as u8 as f32, 1.0 / c.px], transitions::swatch(c, v.v("border_color"))];
    let pattern = match matte {
        Some(m) => m.clone(),
        None if mode == 9 && shape < 4 => {
            let (pw, ph) = (a.width().div_ceil(2) + 1, a.height().div_ceil(2) + 1);
            c.pass(&M, "tr_pattern").modes(&[mode, shape]).u(&u).at(pw, ph, Fmt::R32Float)?
        }
        None => dummy2(),
    };
    c.pass(&M, "tr_wipe").modes(&[mode, shape]).ins(&[a, b, &pattern]).u(&u).out(a)
}
/// The field of a kind (see trans_wipe.metal).
fn kind_mode(kind: &str, v: &P) -> i32 {
    match kind {
        "wipe" => 0,
        "iris" => 1,
        "clock_wipe" => 2,
        "barn_door" => 3,
        "bands" => 4 + v.i("pattern").clamp(0, 2),
        "x_wipe" => 7,
        "spiral_wipe" => 8,
        "matte_wipe" => 10,
        _ => 9,
    }
}
/// Size at which an iris shape covers the whole frame (mirrors `iris_gauge`), in frame heights.
fn iris_reach(shape: i32, q: [f32; 2], r: [f32; 2], w: f32, h: f32) -> f32 {
    let mut far = 0f32;
    // (the notches of an arrow or a cross are narrow: few places along the sides would miss how far out they are)
    for i in 0..=720 {
        let t = i as f32 / 720.0;
        for (x, y) in [(t * w, 0.0), (t * w, h), (0.0, t * h), (w, t * h)] {
            let (dx, dy) = ((x - q[0]) / h, (y - q[1]) / h);
            far = far.max(iris_gauge(shape, dx * r[0] + dy * r[1], -dx * r[1] + dy * r[0], w / h))
        }
    }
    far * 1.02 + 1e-3
}
fn ray_gauge(x: f32, y: f32, v: &[[f32; 2]]) -> f32 {
    let r = x.hypot(y);
    if r < 1e-6 {
        return 0.0;
    }
    let (d, mut k) = ([x / r, y / r], 1e-4f32);
    for (i, a) in v.iter().enumerate() {
        let n = v[(i + 1) % v.len()];
        let e = [n[0] - a[0], n[1] - a[1]];
        let den = d[0] * e[1] - d[1] * e[0];
        if den.abs() < 1e-7 {
            continue;
        }
        let (t, s) = ((a[0] * e[1] - a[1] * e[0]) / den, (a[0] * d[1] - a[1] * d[0]) / den);
        if t > 0.0 && (-1e-4..=1.0001).contains(&s) {
            k = k.max(t)
        }
    }
    r / k
}
const CROSS: [[f32; 2]; 12] = [
    [-0.32, -1.0],
    [0.32, -1.0],
    [0.32, -0.32],
    [1.0, -0.32],
    [1.0, 0.32],
    [0.32, 0.32],
    [0.32, 1.0],
    [-0.32, 1.0],
    [-0.32, 0.32],
    [-1.0, 0.32],
    [-1.0, -0.32],
    [-0.32, -0.32],
];
const ARROW: [[f32; 2]; 7] = [[0.0, -1.1], [0.95, 0.05], [0.4, 0.05], [0.4, 0.9], [-0.4, 0.9], [-0.4, 0.05], [-0.95, 0.05]];
fn iris_gauge(shape: i32, x: f32, y: f32, aspect: f32) -> f32 {
    let r = x.hypot(y);
    let polygon = |n: f32, inner: f32| {
        let an = PI / n;
        let mut th = x.atan2(-y);
        if inner >= 0.999 {
            th -= an;
            th -= 2.0 * an * (th / (2.0 * an)).round();
            return r * th.cos() / an.cos();
        }
        th = (th - 2.0 * an * (th / (2.0 * an)).round()).abs();
        let (bx, by) = (inner * an.sin(), inner * an.cos());
        let (dx, dy) = (bx, by - 1.0);
        let k = -dx / (th.sin() * dy - th.cos() * dx);
        r / k.max(1e-5)
    };
    match shape {
        0 => r,
        1 => (x.abs() / aspect).max(y.abs()),
        2 => x.abs() + y.abs(),
        3 => polygon(3.0, 1.0),
        4 => polygon(5.0, 0.42),
        5 => {
            if r < 1e-6 {
                return 0.0;
            }
            let (dx, dy) = (x / r, -y / r);
            let (mut lo, mut hi) = (0.2f32, 1.6f32);
            for _ in 0..18 {
                let m = (lo + hi) * 0.5;
                let (qx, qy) = (dx * m, dy * m);
                let f = qx * qx + qy * qy - 1.0;
                if f * f * f - qx * qx * qy * qy * qy < 0.0 { lo = m } else { hi = m }
            }
            r / lo
        }
        6 => (x / aspect).hypot(y),
        7 => x.abs().max(y.abs()),
        8 => polygon(5.0, 1.0),
        9 => polygon(6.0, 1.0),
        10 => ray_gauge(x, y, &CROSS),
        11 => ray_gauge(x, y, &ARROW),
        _ => {
            let k = 0.55f32;
            let (b, big) = ((1.0 - k * k) / (2.0 * k), 1.0 / (2.0 * k) + k * 0.5);
            if r < 1e-6 {
                return 0.0;
            }
            let q = y.abs() / r * b;
            r / ((q * q + big * big - b * b).max(1e-6).sqrt() - q)
        }
    }
}
