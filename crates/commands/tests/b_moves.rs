//! clip-pan-zoom in pixels: what fills the frame at the first and the last picture is the part of the picture that was asked for, in the middle it is
//! what the ease says, and swapped it goes the other way.
mod cutting;
use cutting::*;
use serde_json::json;

const W: usize = 320;
const H: usize = 180;
/// A picture that says where in it one is: smooth, so that any resampling shows the same.
fn look(x: f64, y: f64) -> [f32; 3] {
    [(0.1 + 0.8 * x) as f32, (0.1 + 0.8 * y) as f32, (0.5 + 0.3 * (x * 9.0).sin() * (y * 7.0).cos()) as f32]
}
/// What part of the picture fills the frame: from the values at two opposite places of it, in shares of the picture.
fn seen(p: &[[f32; 4]]) -> [f64; 4] {
    let at = |i: usize, j: usize| p[j * W + i];
    let place = |c: [f32; 4]| ((c[0] as f64 - 0.1) / 0.8, (c[1] as f64 - 0.1) / 0.8);
    let (a, b) = (place(at(40, 30)), place(at(W - 41, H - 31)));
    let (w, h) = ((b.0 - a.0) * W as f64 / (W - 81) as f64, (b.1 - a.1) * H as f64 / (H - 61) as f64);
    [a.0 - w * 40.5 / W as f64, a.1 - h * 30.5 / H as f64, w, h]
}
#[test]
fn the_parts_of_a_move_in_pixels() {
    let f = picture_film("moves", 50, (W * 2, H * 2), (W as u32, H as u32), |_, x, y| look(x as f64 / (W * 2) as f64, y as f64 / (H * 2) as f64));
    let near = |p: [f64; 4], q: [f64; 4], what: &str| assert!(p.iter().zip(q).all(|(a, b)| (a - b).abs() < 0.0015), "{what}: {p:?} instead of {q:?}");
    let (a, b) = ([0.05, 0.1, 0.5, 0.5], [0.4, 0.3, 0.6, 0.6]);
    let part = |p: [f64; 4]| json!({"x": format!("{}%", p[0] * 100.0), "y": format!("{}%", p[1] * 100.0), "w": format!("{}%", p[2] * 100.0)});
    for (ease, e) in [("linear", [0.0, 0.0, 1.0, 1.0]), ("ease_in", [0.42, 0.0, 1.0, 1.0]), ("ease_out", [0.0, 0.0, 0.58, 1.0]), ("ease_both", [0.42, 0.0, 0.58, 1.0])] {
        f.call("pan_zoom", json!({"op": "set", "clips": [f.clip], "start": part(a), "end": part(b), "ease": ease}));
        near(seen(&f.picture(0)), a, &format!("{ease}, first frame"));
        near(seen(&f.picture(49)), b, &format!("{ease}, last frame"));
        // every pixel of the first frame, not only where it lies
        let p = f.picture(0);
        for j in (3..H - 3).step_by(7) {
            for i in (3..W - 3).step_by(7) {
                let want = look(a[0] + a[2] * (i as f64 + 0.5) / W as f64, a[1] + a[3] * (j as f64 + 0.5) / H as f64);
                assert!((0..3).all(|c| (p[j * W + i][c] - want[c]).abs() < 0.004), "{i} {j}: {:?} instead of {want:?}", p[j * W + i]);
            }
        }
        // between them the size and the place go as the ease does, by a cubic that is solved here
        for n in [12, 24, 25, 37] {
            let x = n as f64 / 49.0;
            let of = |p: f64, q: f64, u: f64| 3.0 * (1.0 - u).powi(2) * u * p + 3.0 * (1.0 - u) * u * u * q + u.powi(3);
            let (mut lo, mut hi) = (0.0, 1.0);
            for _ in 0..80 {
                let m = (lo + hi) / 2.0;
                if of(e[0], e[2], m) < x { lo = m } else { hi = m }
            }
            let k = of(e[1], e[3], lo);
            let z = 1.0 / a[2] + (1.0 / b[2] - 1.0 / a[2]) * k;
            // where the middle of the frame looks, in sizes of the picture as it is enlarged
            let mid = |p: [f64; 4], i: usize| (p[i] + p[i + 2] / 2.0 - 0.5) / p[2];
            let at = |i: usize| (mid(a, i) + (mid(b, i) - mid(a, i)) * k) / z + 0.5 - 0.5 / z;
            near(seen(&f.picture(n)), [at(0), at(1), 1.0 / z, 1.0 / z], &format!("{ease}, frame {n}"));
        }
        f.call("pan_zoom", json!({"op": "swap", "clips": [f.clip]}));
        near(seen(&f.picture(0)), b, "swapped, first frame");
        near(seen(&f.picture(49)), a, "swapped, last frame");
    }
    // the shape of the frame is kept unless the picture may be stretched
    assert!(f.no("pan_zoom", json!({"op": "set", "clips": [f.clip], "start": {"w": "50%", "h": "25%"}, "end": {"w": "100%"}})).contains("not the shape of the frame"));
    f.call("pan_zoom", json!({"op": "set", "clips": [f.clip], "start": {"x": 0, "y": 0, "w": "50%", "h": "25%"}, "end": {"w": "100%"}, "lock": false}));
    near(seen(&f.picture(0)), [0.0, 0.0, 0.5, 0.25], "stretched");
    // every ready-made move begins and ends where its name says
    for (preset, p, q) in [
        ("zoom_in", [0.0, 0.0, 1.0, 1.0], [0.1, 0.1, 0.8, 0.8]),
        ("zoom_out", [0.1, 0.1, 0.8, 0.8], [0.0, 0.0, 1.0, 1.0]),
        ("pan_left", [0.2, 0.1, 0.8, 0.8], [0.0, 0.1, 0.8, 0.8]),
        ("pan_right", [0.0, 0.1, 0.8, 0.8], [0.2, 0.1, 0.8, 0.8]),
        ("pan_up", [0.1, 0.2, 0.8, 0.8], [0.1, 0.0, 0.8, 0.8]),
        ("pan_down", [0.1, 0.0, 0.8, 0.8], [0.1, 0.2, 0.8, 0.8]),
        ("push_in_left", [0.0, 0.0, 1.0, 1.0], [0.0, 0.1, 0.8, 0.8]),
        ("push_in_right", [0.0, 0.0, 1.0, 1.0], [0.2, 0.1, 0.8, 0.8]),
    ] {
        f.call("pan_zoom", json!({"op": "set", "clips": [f.clip], "preset": preset, "amount": 1.25}));
        near(seen(&f.picture(0)), p, preset);
        near(seen(&f.picture(49)), q, preset);
    }
}
