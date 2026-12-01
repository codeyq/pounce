//! Transitions that move pictures: sheets that slide, cards and cubes in space, a page that turns.
use super::blur::Edge;
use super::blurs::{self, Path};
use super::transitions::{self, Course};
use super::*;
use std::f32::consts::PI;

pub(super) static M: Module = Module::new("fx.trans_move", &[include_str!("trans_move.metal")]);

/// Unit vector of a DIR choice (left, right, up, down).
pub(super) fn direction(v: &P) -> [f32; 2] {
    [[-1.0, 0.0], [1.0, 0.0], [0.0, -1.0], [0.0, 1.0]][v.i("direction").clamp(0, 3) as usize]
}
/// Push, slide, cover, split. The shutter is open around the middle of the frame for a share of it.
pub(super) fn sheets(c: &mut Ctx, kind: &str, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let (w, h) = (a.width() as f32, a.height() as f32);
    let half = v.pct("motion_blur") * 0.5;
    let (open, shut) = (course.near(-half), course.near(half));
    let (mode, axis, full) = match kind {
        "split" => (3, v.i("axis"), [w * 0.5, h * 0.5]),
        _ => {
            let d = direction(v);
            let mode = match kind {
                "push" => 2,
                "slide" => 0,
                _ => 1,
            };
            (mode, 0, [d[0] * w, d[1] * h])
        }
    };
    let at = |e: f32| match mode {
        2 => [full[0] * e, full[1] * e, full[0] * (e - 1.0), full[1] * (e - 1.0)],
        1 => [0.0, 0.0, full[0] * (e - 1.0), full[1] * (e - 1.0)],
        3 => [full[0] * e * (axis != 1) as u8 as f32, full[1] * e * (axis != 0) as u8 as f32, 0.0, 0.0],
        _ => [full[0] * e, full[1] * e, 0.0, 0.0],
    };
    let (from, to) = (at(open), at(shut));
    // how far what moves gets while the shutter is open
    let way = if mode == 1 { [to[2] - from[2], to[3] - from[3]] } else { [to[0] - from[0], to[1] - from[1]] };
    let travel = way[0].hypot(way[1]);
    let u = |n: f32, first: f32, pad: f32| {
        let k = 1.0 / (n * first);
        [from, to, [n, axis as f32, first, pad], [w, h, way[0] * k, way[1] * k], [0.0; 4], [f32::MIN, f32::MIN, f32::MAX, f32::MAX]]
    };
    if travel < 0.75 {
        return c.pass(&M, "tr_move").modes(&[mode, 0]).ins(&[a, b]).u(&u(1.0, 1.0, 0.0)).out(a);
    }
    // a step of the shutter is not seen
    let n = (travel / [3.0, 2.0, 1.5][c.quality() as usize]).ceil().max(2.0);
    let first = n.sqrt().ceil().clamp(2.0, 16.0);
    let second = (n / first).ceil().clamp(1.0, 24.0);
    let pad = (travel * 0.5).ceil() + 2.0;
    let u = u(second, first, pad);
    let extra = pad as u32 * 2;
    let (sw, sh) = (a.width() + if way[0] != 0.0 { extra } else { 0 }, a.height() + if way[1] != 0.0 { extra } else { 0 });
    if mode == 3 {
        // which half (quarter): bits for right and lower
        let sides: &[i32] = match axis {
            0 => &[0, 1],
            1 => &[0, 2],
            _ => &[0, 1, 2, 3],
        };
        let zero = c.pass(&M, "tr_zero").at(4, 4, fmt::RGBA16F)?;
        let (mut strips, mut covers) = (vec![zero.clone(); 4], vec![zero; 4]);
        for s in sides {
            let (t, cv) = (c.tex(sw, sh, fmt::RGBA16F), c.tex(sw, sh, fmt::R16F));
            c.pass(&M, "tr_strip").modes(&[mode, *s]).ins(&[a, b]).u(&u).into(&[&t, &cv])?;
            (strips[*s as usize], covers[*s as usize]) = (t, cv);
        }
        let ins: Vec<&Tex> = strips.iter().chain(&covers).chain([b]).collect();
        return c.pass(&M, "tr_halves_over").modes(&[mode, 0]).ins(&ins).u(&u).out(a);
    }
    // (what is pushed lies beside each other and covers everything)
    let (strip, cv) = (c.tex(sw, sh, fmt::RGBA16F), if mode == 2 { dummy_write() } else { c.tex(sw, sh, fmt::R16F) });
    let mut u = u;
    let mut drawn = [0, 0, sw, sh];
    if mode != 2 {
        // what one sheet passes over in the parts of the way that the first step adds up; the strip is clear around it
        let k = if mode == 1 { 2 } else { 0 };
        for (i, size) in [w, h].into_iter().enumerate() {
            let beside = if way[i] != 0.0 { pad } else { 0.0 };
            let (mid, half) = ((from[k + i] + to[k + i]) * 0.5 + beside, u[3][2 + i].abs() * (first - 1.0) * 0.5);
            let (lo, hi) = (mid - half - 0.5, mid + half + size + 0.5);
            (u[5][i], u[5][2 + i]) = (lo - 1.0, hi + 1.0);
            let most = [sw, sh][i];
            let begin = ((lo - 2.0).max(0.0) as u32).min(most - 1);
            let end = ((hi + 3.0).max(0.0) as u32).clamp(begin + 1, most);
            (drawn[i], drawn[2 + i]) = (begin, end - begin);
        }
        u[4] = [drawn[0] as f32, drawn[1] as f32, 0.0, 0.0]
    }
    let pass = c.pass(&M, "tr_strip").modes(&[mode, 0]).ins(&[a, b]).u(&u);
    pass.dispatch(&[&strip, &cv], drawn[2] as usize, drawn[3] as usize)?;
    let under = if mode == 1 { a } else { b };
    c.pass(&M, "tr_strip_over").modes(&[mode, 0]).ins(&[&strip, under, &cv]).u(&u).out(a)
}
pub(super) fn whip(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let (w, h, d, amount) = (a.width() as f32, a.height() as f32, direction(v), v.pct("amount"));
    let side = if d[0] != 0.0 { w } else { h };
    // a swing over one and a half pictures that hardly moves at first, flies, and settles
    let swing = |x: f32| if x < 0.5 { 0.5 * (2.0 * x).powf(4.0) } else { 1.0 - 0.5 * (2.0 - 2.0 * x).powf(4.0) };
    let e = swing(course.at());
    let reach = 1.5 * side;
    let (oa, ob) = (reach * e, reach * (e - 1.0));
    // the join lies half way between the two pictures, along the way B comes from
    let seam = if d[0] + d[1] < 0.0 { 1.25 * side - reach * e } else { 0.25 * side - reach * e };
    let u = [[d[0] * oa, d[1] * oa, d[0] * ob, d[1] * ob], [-d[0], -d[1], seam, 0.0]];
    // as fast as it moves, with a shutter that the amount opens; never longer than a third of the picture
    let span = (swing(course.near(0.5)) - swing(course.near(-0.5))).abs() * reach;
    let bell = (PI * course.raw).sin().powi(2);
    let len = (span * (0.25 + amount * 0.75) + bell * amount * 0.22 * side).min(side * (0.15 + 0.35 * amount));
    let path = Path::Line(d, len);
    if !blurs::moves(path, w, h) {
        return c.pass(&M, "tr_whip").modes(&[0, 0]).ins(&[a, b]).u(&u).out(a);
    }
    let light = c.pass(&M, "tr_whip").modes(&[1, 0]).ins(&[a, b]).u(&u).at(a.width(), a.height(), fmt::RGBA16F)?;
    blurs::along(c, light, path, Edge::Mirror)
}
/// A blow to the camera: the picture jumps about, worst in the middle, where the cut is, and comes to rest. The sides mirror the picture.
pub(super) fn shake(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let (w, h, amount) = (a.width() as f64, a.height() as f64, v.pct("amount") as f64);
    let hit = c.pass(&transitions::M, "tr_dissolve").modes(&[0, 0]).ins(&[a, b, &dummy2()]).u(&transitions::cut_at(course)).like(a)?;
    // how far from the blow, 0..1 at it: rises late and quickly, falls slowly
    let force = |x: f64| if x < 0.5 { (2.0 * x).powi(3) } else { (2.0 - 2.0 * x).powf(1.8) };
    let secs = c.env.plan.seq.rate.frame_dur().secs();
    let f0 = course.secs / secs;
    let hz = v.f("frequency") as f64;
    // sums of sines that never meet again: the same at every size and on every machine
    let seed = course.seed as f64;
    let noise = |k: f64, t: f64| {
        let a = std::f64::consts::TAU * hz * t;
        ((a * 1.00 + k * 1.7 + seed).sin() + 0.6 * (a * 1.618 + k * 4.1 + seed * 0.37).sin() + 0.35 * (a * 2.414 + k * 2.9).sin()) / 1.95
    };
    let at = |frames: f64| -> Mat3 {
        let x = (course.raw as f64 + frames * course.frame() as f64).clamp(0.0, 1.0);
        let k = force(x) * amount;
        let t = (f0 + frames) * secs;
        let (dx, dy, r) = (noise(0.0, t) * k * 0.075 * h, noise(1.0, t) * k * 0.060 * h, noise(2.0, t) * k * 0.045);
        // a little closer, so that less of the mirror is seen
        let z = 1.0 / (1.0 + 0.10 * k);
        let (s, co) = r.sin_cos();
        let (cx, cy) = (w * 0.5, h * 0.5);
        // from the output to the picture
        let m = [co * z, -s * z, 0.0, s * z, co * z, 0.0];
        Mat3([m[0], m[1], cx - m[0] * (cx + dx) - m[1] * (cy + dy), m[3], m[4], cy - m[3] * (cx + dx) - m[4] * (cy + dy), 0.0, 0.0, 1.0])
    };
    let half = v.pct("motion_blur") as f64 * 0.5;
    // how far a corner gets while the shutter is open
    let place = |m: &Mat3| m.apply([w, h, 1.0]);
    let steps: Vec<[f64; 3]> = (0..=8).map(|i| place(&at(half * (i as f64 / 4.0 - 1.0)))).collect();
    let travel: f64 = steps.windows(2).map(|s| (s[1][0] - s[0][0]).hypot(s[1][1] - s[0][1])).sum();
    let spread = |n: usize, half: f64| -> Vec<f64> { (0..n).map(|i| half * ((i as f64 + 0.5) / n as f64 * 2.0 - 1.0)).collect() };
    if travel < 0.75 {
        return distort::projective(c, &hit, &[at(0.0)], Edge::Mirror, true);
    }
    if travel < 14.0 {
        let maps: Vec<Mat3> = spread(9, half).into_iter().map(at).collect();
        return distort::projective(c, &hit, &maps, Edge::Mirror, true);
    }
    // a step of the shutter is not seen: nine parts of the way, each of them smeared over nine parts of its own
    let fine: Vec<Mat3> = spread(9, half / 9.0).into_iter().map(at).collect();
    let near = distort::projective(c, &hit, &fine, Edge::Mirror, false)?;
    let home = at(0.0).inverse();
    let coarse: Vec<Mat3> = spread(9, half).into_iter().map(|f| home.mul(&at(f))).collect();
    distort::projective(c, &near, &coarse, Edge::Mirror, true)
}
/// The pictures become frames of a strip of film that runs past, and the last one fills the frame again.
pub(super) fn strip(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let d = direction(v);
    let frames = v.i("frames").max(1) as f32;
    // away from the film, along it, and back; the run begins and ends softly
    let away = |x: f32| {
        let k = |t: f32| t * t * (3.0 - 2.0 * t);
        let near = k((x / 0.28).clamp(0.0, 1.0)) * k(((1.0 - x) / 0.28).clamp(0.0, 1.0));
        1.0 - 0.24 * near
    };
    let run = |x: f32| {
        let t = ((x - 0.10) / 0.80).clamp(0.0, 1.0);
        frames * t * t * t * (t * (t * 6.0 - 15.0) + 10.0)
    };
    let half = v.pct("motion_blur") * 0.5;
    let (x0, x1) = (run(course.even(-half)), run(course.even(half)));
    let (w, h, z) = (a.width() as f32, a.height() as f32, away(course.even(0.0)));
    // the film runs against the direction the pictures move in
    let d = [-d[0], -d[1]];
    let pitch = if d[0] == 0.0 { h } else { w } * 1.055 * z;
    let travel = (x1 - x0) * pitch;
    let u = |open: f32, n: f32, encode: f32, pad: [f32; 2]| {
        [[d[0], d[1], z, (x0 + x1) * 0.5], [open, frames, n, encode], [w, h, -pad[0], -pad[1]]]
    };
    if travel < 0.75 {
        return c.pass(&M, "tr_film").ins(&[a, b]).u(&u(0.0, 8.0, 1.0, [0.0; 2])).out(a);
    }
    // a step of the shutter is not seen: short parts of the way first, then those beside each other
    let n = (travel / [3.0, 2.5, 2.0][c.quality() as usize]).ceil().max(6.0);
    let first = n.sqrt().ceil().clamp(6.0, 10.0);
    let second = (n / first).ceil().clamp(1.0, 24.0);
    let pad = (travel * 0.5).ceil() + 2.0;
    let pads = [pad * d[0].abs(), pad * d[1].abs()];
    let (sw, sh) = (a.width() + 2 * pads[0] as u32, a.height() + 2 * pads[1] as u32);
    let strip = c.pass(&M, "tr_film").modes(&[0, 0]).ins(&[a, b]).u(&u((x1 - x0) * 0.5 / second, first, 0.0, pads)).at(sw, sh, fmt::RGBA16F)?;
    let over = [[d[0] * travel, d[1] * travel, second, 0.0], [pads[0], pads[1], 0.0, 0.0]];
    c.pass(&M, "tr_film_over").ins(&[&strip]).u(&over).out(a)
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct FaceU {
    m: [[f32; 4]; 3],
    k: [f32; 4],
}
#[repr(C)]
#[derive(Copy, Clone, bytemuck::Pod, bytemuck::Zeroable)]
struct FacesU {
    f: [FaceU; 2],
    c: [f32; 4],
}
/// A picture of w×h in space (x right, y down, z away from the viewer, the frame at z = 0): its middle and its axes per pixel, seen from `eye` in
/// front of the frame.
fn face(mid: [f64; 3], across: [f64; 3], down: [f64; 3], eye: f64, (w, h): (f64, f64), light: f32, shown: bool) -> FaceU {
    let corner = [0, 1, 2].map(|i| mid[i] - across[i] * w * 0.5 - down[i] * h * 0.5);
    // homogeneous screen position of a direction (one = 0) or a place (one = 1)
    let col = |p: [f64; 3], one: f64| {
        let z = eye * one + p[2];
        [eye * p[0] + z * w * 0.5, eye * p[1] + z * h * 0.5, z]
    };
    let (a, b, o) = (col(across, 0.0), col(down, 0.0), col(corner, 1.0));
    let n = Mat3([a[0], b[0], o[0], a[1], b[1], o[1], a[2], b[2], o[2]]).inverse().0;
    let row = |i: usize| [n[i * 3] as f32, n[i * 3 + 1] as f32, n[i * 3 + 2] as f32, 0.0];
    FaceU { m: [row(0), row(1), row(2)], k: [light, shown as u8 as f32, 0.0, 0.0] }
}
/// Cube and flip: the next picture stands on the side that comes, at a right angle or on the back.
pub(super) fn faces(c: &mut Ctx, kind: &str, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    use std::f64::consts::{FRAC_PI_2, PI};
    let (w, h) = (a.width() as f64, a.height() as f64);
    let (d, shade) = (direction(v), v.pct("shading"));
    let upright = d[0] != 0.0;
    let sign = if d[0] + d[1] < 0.0 { 1.0 } else { -1.0 };
    let half = if upright { w } else { h } * 0.5;
    let eye = 3.6 * half;
    let e = course.at() as f64;
    let cube = kind == "cube";
    let (turn, out) = if cube { (FRAC_PI_2, half) } else { (PI, 0.0) };
    let t = e * turn;
    // never nearer than the frame
    let push = half * if cube { t.sin() + t.cos() - 1.0 } else { t.sin() };
    let make = |tau: f64| {
        let (si, co) = tau.sin_cos();
        let (u, z) = (-out * si, out + push - out * co);
        // outward normal · way to the eye
        let shown = si * u + co * (eye + z) > 1e-6 * eye;
        let (mid, axis) = if upright { ([u, 0.0, z], [co, 0.0, -si]) } else { ([0.0, u, z], [0.0, co, -si]) };
        let (across, down) = if upright { (axis, [0.0, 1.0, 0.0]) } else { ([1.0, 0.0, 0.0], axis) };
        face(mid, across, down, eye, (w, h), 1.0 - shade * 0.9 * (1.0 - co.abs() as f32), shown)
    };
    let u = FacesU { f: [make(sign * t), make(sign * (t - turn))], c: [0.0; 4] };
    c.pass(&M, "tr_faces").ins(&[a, b]).params(&[u]).out(a)
}
pub(super) fn page(c: &mut Ctx, v: &P, a: &Tex, b: &Tex, course: &Course) -> Result<Tex> {
    let (w, h) = (a.width() as f32, a.height() as f32);
    let t = v.rad("angle");
    let d = [t.cos(), t.sin()];
    let reach = (d[0].abs() * w + d[1].abs() * h) * 0.5;
    let r = (v.f("radius") * c.px).max(1.0);
    // from just beside the page until roll and shadow have left it
    let (from, to) = (reach + 0.5, -reach - r * 2.2);
    let front = from + (to - from) * course.at();
    let shadow = v.pct("shadow") * (course.at() / 0.05).clamp(0.0, 1.0) * ((1.0 - course.at()) / 0.10).clamp(0.0, 1.0);
    c.pass(&M, "tr_page").ins(&[a, b]).u(&[[d[0], d[1], front, r], [shadow, 0.0, 0.0, 0.0]]).out(a)
}
