//! Polygon and Bezier windows cover what the distance to their outline says, pixel by pixel, whatever their shape, softness and tracking.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::grade::flatten_bezier;
use pn_render::*;
use std::sync::Arc;

const W: u32 = 480;
const H: u32 = 270;
const NODE: Id = 301;
type P = [f32; 2];

/// The definition: signed distance in square units, negative inside, smoothstep over the softness on both sides.
fn cover(w: &Window, uv: P) -> f64 {
    let (s, p) = (schemas::window(), &w.params);
    let get = |id: &str| p.value(s, id, Time::ZERO);
    let (pos, scale, rot, soft) = (get("track_pos"), get("track_scale")[0] as f64, (get("track_rotation")[0] as f64).to_radians(), get("softness"));
    let asp = W as f64 / H as f64;
    let poly = if w.kind == WindowType::Polygon { w.points.clone() } else { flatten_bezier(&w.points) };
    let n = poly.len() as f64;
    let (mx, my) = poly.iter().fold((0.0, 0.0), |a, q| (a.0 + q[0] as f64 / n, a.1 + q[1] as f64 / n));
    let at: Vec<[f64; 2]> = poly
        .iter()
        .take(256)
        .map(|q| {
            let (x, y) = ((q[0] as f64 - mx) * asp, q[1] as f64 - my);
            let (c, s) = (rot.cos() * scale, rot.sin() * scale);
            [x * c - y * s + (mx + pos[0] as f64) * asp, x * s + y * c + my + pos[1] as f64]
        })
        .collect();
    let q = [uv[0] as f64 * asp, uv[1] as f64];
    let (mut d, mut inside) = (f64::MAX, false);
    for i in 0..at.len() {
        let (a, b) = (at[i], at[(i + at.len() - 1) % at.len()]);
        let (e, v) = ([b[0] - a[0], b[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
        let k = ((v[0] * e[0] + v[1] * e[1]) / (e[0] * e[0] + e[1] * e[1]).max(1e-12)).clamp(0.0, 1.0);
        d = d.min((v[0] - e[0] * k).hypot(v[1] - e[1] * k));
        inside ^= (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0];
    }
    let (lo, hi) = (-(soft[0] as f64) - 1e-4, soft[1] as f64 + 1e-4);
    let t = (((if inside { -d } else { d }) - lo) / (hi - lo)).clamp(0.0, 1.0);
    let m = 1.0 - t * t * (3.0 - 2.0 * t);
    if w.invert { 1.0 - m } else { m }
}
fn key(w: &Window) -> Pic {
    let mut s = Setup::new(W, H);
    let mut n = Node { id: NODE, windows: vec![w.clone()], ..Default::default() };
    n.params.set_f(schemas::node(), "exposure", 1.0).unwrap();
    s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: NODE, ..Default::default() }));
    let o = RenderOpts { key: Some((s.clip.id, NODE)), ..opts(W, H) };
    let (p, q) = s.build();
    let f = scene_frame(Scene::Vista, W as usize, H as usize);
    render_at(&p, &q, Time::ZERO, &o, &move |_: &Need| Some(f.clone()))
}
fn check(what: &str, w: &Window) {
    let pic = key(w);
    let (mut worst, mut off, mut covered) = (0f64, 0, 0.0);
    for y in 0..H as usize {
        for x in 0..W as usize {
            let want = cover(w, [(x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32]);
            let d = (pic.at(x, y)[0] as f64 - want).abs();
            covered += want;
            worst = worst.max(d);
            off += (d > 0.004) as usize;
        }
    }
    // a hard edge through the middle of a pixel may fall on either side
    let hard = w.params.value(schemas::window(), "softness", Time::ZERO)[..2] == [0.0; 2];
    assert!(off <= if hard { 12 } else { 0 }, "{what}: {off} pixels differ, by up to {worst:.4}");
    assert!(what.contains("nothing") || covered > 30.0, "{what}: covers {covered:.0} pixels");
}
fn window(kind: WindowType, points: Vec<P>, v: &[(&str, [f32; 4])]) -> Window {
    let mut w = Window { id: 500, kind, points, ..Default::default() };
    w.params.set(schemas::window(), "softness", [0.0; 4], None).unwrap();
    for (k, x) in v {
        w.params.set(schemas::window(), k, *x, None).unwrap()
    }
    w
}
fn ring(n: usize, r: f32, dent: f32) -> Vec<P> {
    (0..n).map(|i| (i as f32 / n as f32 * std::f32::consts::TAU, if i % 2 == 1 { r * dent } else { r })).map(|(a, r)| [0.5 + r * 0.5625 * a.cos(), 0.5 + r * a.sin()]).collect()
}
#[test]
fn every_outline() {
    let soft = |x: f32, y: f32| ("softness", [x, y, x, y]);
    let shapes: Vec<(&str, WindowType, Vec<P>)> = vec![
        ("triangle", WindowType::Polygon, vec![[0.2, 0.2], [0.8, 0.3], [0.4, 0.9]]),
        ("rectangle", WindowType::Polygon, vec![[0.3, 0.3], [0.7, 0.3], [0.7, 0.6], [0.3, 0.6]]),
        ("star", WindowType::Polygon, ring(24, 0.4, 0.35)),
        ("crossing itself", WindowType::Polygon, vec![[0.2, 0.2], [0.8, 0.8], [0.8, 0.2], [0.2, 0.8]]),
        ("beyond the frame", WindowType::Polygon, vec![[-0.3, 0.4], [1.4, 0.2], [0.9, 1.3]]),
        ("around the frame", WindowType::Polygon, vec![[-2.0, -2.0], [3.0, -2.0], [3.0, 3.0], [-2.0, 3.0]]),
        ("300 corners", WindowType::Polygon, ring(300, 0.4, 0.9)),
        ("Bezier", WindowType::Bezier, ring(24, 0.35, 1.0)),
    ];
    for (name, kind, points) in shapes {
        for s in [soft(0.0, 0.0), soft(0.01, 0.0), soft(0.0, 0.03), soft(0.08, 0.2), soft(0.5, 0.5)] {
            check(&format!("{name} softness {:?}", s.1), &window(kind, points.clone(), &[s]));
        }
    }
}
#[test]
fn tracking_moves_the_outline() {
    let points = ring(24, 0.3, 0.6);
    for (kind, pos, scale, rot) in [
        (WindowType::Polygon, [0.1, -0.15], 1.0, 0.0),
        (WindowType::Polygon, [0.0, 0.0], 1.7, 0.0),
        (WindowType::Polygon, [0.0, 0.0], 0.2, 0.0),
        (WindowType::Polygon, [-0.2, 0.1], 0.8, 73.0),
        (WindowType::Bezier, [0.05, 0.05], 1.31, -130.0),
    ] {
        for s in [0.0, 0.03] {
            let v = [("track_pos", [pos[0], pos[1], 0.0, 0.0]), ("track_scale", [scale, 0.0, 0.0, 0.0]), ("track_rotation", [rot, 0.0, 0.0, 0.0]), ("softness", [s; 4])];
            let mut w = window(kind, points.clone(), &v);
            check(&format!("{pos:?} ×{scale} {rot}° softness {s}"), &w);
            w.invert = true;
            check(&format!("{pos:?} ×{scale} {rot}° softness {s} inverted"), &w);
        }
    }
}
// ------------------------------------------------------------------ tilted by tracking
/// The plane that a window lies on, as color-spaces.md 9.5 has it: from a place of the window before it moved to where it is seen, in picture heights.
/// `x' = c + pos + scale R exp([[p, q], [q, -p]]) d / (1 + v . d)`, `d = x - c`. Here its inverse, in closed form, and how near the horizon it is; None: past it.
fn flat(c: [f64; 2], v: &[(&str, [f64; 2])], seen: [f64; 2]) -> (Option<[f64; 2]>, f64) {
    let get = |id: &str, d: [f64; 2]| v.iter().find(|x| x.0 == id).map_or(d, |x| x.1);
    let (pos, scale, rot, sh, pv) = (get("track_pos", [0.0; 2]), get("track_scale", [1.0, 0.0])[0], get("track_rotation", [0.0; 2])[0].to_radians(), get("track_shear", [0.0; 2]), get("track_persp", [0.0; 2]));
    let asp = W as f64 / H as f64;
    let y = [seen[0] - c[0] - pos[0] * asp, seen[1] - c[1] - pos[1]];
    // unturned and unscaled
    let (cs, sn) = (rot.cos() / scale, rot.sin() / scale);
    let y = [cs * y[0] + sn * y[1], -sn * y[0] + cs * y[1]];
    // exp of the negative shear, by its series
    let (p, q) = (-sh[0], -sh[1]);
    let l2 = p * p + q * q;
    let (mut ch, mut k, mut f) = (1.0, 1.0, 1.0);
    for n in 1..20 {
        f *= l2 / ((2 * n - 1) as f64 * (2 * n) as f64);
        ch += f;
        k += f / (2 * n + 1) as f64
    }
    let z = [(ch + k * p) * y[0] + k * q * y[1], k * q * y[0] + (ch - k * p) * y[1]];
    let w = 1.0 - pv[0] * z[0] - pv[1] * z[1];
    ((w > 0.0).then(|| [c[0] + z[0] / w, c[1] + z[1] / w]), w)
}
fn smooth(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
/// What a window that did not move covers at a place (picture heights).
fn still(w: &Window, x: [f64; 2]) -> f64 {
    let (s, asp) = (schemas::window(), W as f64 / H as f64);
    let get = |id: &str| w.params.value(s, id, Time::ZERO).map(|v| v as f64);
    let (c, z, soft, rot) = (get("center"), get("size"), get("softness"), get("rotation")[0].to_radians());
    let d = [x[0] - c[0] * asp, x[1] - c[1]];
    let d = [d[0] * rot.cos() + d[1] * rot.sin(), -d[0] * rot.sin() + d[1] * rot.cos()];
    match w.kind {
        WindowType::Circle => 1.0 - smooth(1.0 - soft[0] - 1e-6, 1.0 + soft[1] + 1e-6, (d[0] / (z[0] * asp)).hypot(d[1] / z[1])),
        WindowType::Linear => {
            let e = [-d[0] / (z[0] * asp), d[0] / (z[0] * asp), -d[1] / z[1], d[1] / z[1]];
            (0..4).map(|i| 1.0 - smooth(-soft[i].max(1e-4), soft[i].max(1e-4), e[i] - 1.0)).product()
        }
        _ => 1.0 - smooth(-(soft[0] + soft[1]).max(1e-4), (soft[0] + soft[1]).max(1e-4), d[1]),
    }
}
#[test]
fn tilted_windows_are_flat_ones_seen_on_their_plane() {
    let asp = W as f64 / H as f64;
    let tilts: [(&str, &[(&str, [f64; 2])]); 6] = [
        ("stretched", &[("track_shear", [0.3, 0.0])]),
        ("sheared", &[("track_shear", [0.1, -0.4])]),
        ("turned away", &[("track_persp", [0.9, 0.0])]),
        ("turned up", &[("track_persp", [-0.3, -1.1])]),
        ("all of it", &[("track_pos", [0.06, -0.04]), ("track_scale", [1.3, 0.0]), ("track_rotation", [-25.0, 0.0]), ("track_shear", [-0.2, 0.15]), ("track_persp", [0.5, 0.7])]),
        ("to the horizon", &[("track_persp", [2.6, 0.4])]),
    ];
    let mut n = 0;
    for kind in [WindowType::Circle, WindowType::Linear, WindowType::Gradient, WindowType::Polygon, WindowType::Bezier] {
        for (what, v) in tilts {
            for invert in [false, true] {
                let mut w = Window { id: 500, kind, invert, ..Default::default() };
                let s = schemas::window();
                w.params.set_json(s, "center", &serde_json::json!([0.45, 0.52]), None).unwrap();
                w.params.set_json(s, "size", &serde_json::json!([0.2, 0.26]), None).unwrap();
                w.params.set_json(s, "rotation", &serde_json::json!(20), None).unwrap();
                let shaped = matches!(kind, WindowType::Polygon | WindowType::Bezier);
                w.params.set_json(s, "softness", &if shaped { serde_json::json!([0.03, 0.05, 0, 0]) } else { serde_json::json!([0.2, 0.3, 0.15, 0.25]) }, None).unwrap();
                let p = [[0.3f32, 0.3], [0.62, 0.25], [0.66, 0.6], [0.5, 0.78], [0.28, 0.7]];
                w.points = match kind {
                    WindowType::Polygon => p.to_vec(),
                    WindowType::Bezier => p.iter().flat_map(|q| [[q[0] - 0.03, q[1] + 0.02], *q, [q[0] + 0.03, q[1] - 0.02]]).collect(),
                    _ => vec![],
                };
                let c = if shaped {
                    let q = if kind == WindowType::Polygon { w.points.clone() } else { flatten_bezier(&w.points) };
                    let k = q.len() as f64;
                    q.iter().fold([0.0; 2], |a, q| [a[0] + q[0] as f64 * asp / k, a[1] + q[1] as f64 / k])
                } else {
                    [0.45 * asp, 0.52]
                };
                let before = w.clone();
                for (id, x) in v {
                    let x = if matches!(*id, "track_scale" | "track_rotation") { serde_json::json!(x[0]) } else { serde_json::json!(x) };
                    w.params.set_json(s, id, &x, None).unwrap()
                }
                let mut plain = w.clone();
                plain.params.reset("track_shear");
                plain.params.reset("track_persp");
                let get = |id: &str, d: [f64; 2]| v.iter().find(|x| x.0 == id).map_or(d, |x| x.1);
                let (pos, scale, turn) = (get("track_pos", [0.0; 2]), get("track_scale", [1.0; 2])[0], get("track_rotation", [0.0; 2])[0].to_radians());
                let turn = (turn.cos(), turn.sin());
                let pic = key(&w);
                let (mut worst, mut covered, mut beyond) = ((0f64, 0, 0), 0.0, 0);
                for y in 0..H as usize {
                    for x in 0..W as usize {
                        let uv = [(x as f64 + 0.5) / H as f64, (y as f64 + 0.5) / H as f64];
                        let (at, near) = flat(c, v, uv);
                        // on the horizon itself a pixel is all of the plane
                        if near.abs() < 0.02 {
                            continue;
                        }
                        let m = match at {
                            None => {
                                beyond += 1;
                                0.0
                            }
                            // softness of an outline and the length of a gradient are of the frame: they do not grow with the window
                            Some(q) if shaped => {
                                let d = [(q[0] - c[0]) * scale, (q[1] - c[1]) * scale];
                                let sim = [c[0] + pos[0] * asp + d[0] * turn.0 - d[1] * turn.1, c[1] + pos[1] + d[0] * turn.1 + d[1] * turn.0];
                                let m = cover(&plain, [(sim[0] / asp) as f32, sim[1] as f32]);
                                if invert { 1.0 - m } else { m }
                            }
                            Some(q) if kind == WindowType::Gradient => still(&before, [c[0] + (q[0] - c[0]) * scale, c[1] + (q[1] - c[1]) * scale]),
                            Some(q) => still(&before, q),
                        };
                        let m = if invert { 1.0 - m } else { m };
                        covered += m;
                        let d = (pic.at(x, y)[0] as f64 - m).abs();
                        if d > worst.0 {
                            worst = (d, x, y)
                        }
                    }
                }
                let share = covered / (W * H) as f64;
                assert!(worst.0 < 0.012, "{kind:?} {what} {invert}: {worst:?}");
                assert!((0.02..0.98).contains(&share), "{kind:?} {what}: {share}");
                assert_eq!(beyond > 0, what == "to the horizon", "{what}: {beyond}");
                // it is another mask than the one that is not tilted
                let other = key(&plain);
                assert!(other.px.iter().zip(&pic.px).filter(|(a, b)| (a[0] - b[0]).abs() > 0.05).count() > 400, "{kind:?} {what}");
                n += 1
            }
        }
    }
    assert_eq!(n, 60);
}
