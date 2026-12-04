//! fx-surface-track: a cloth that is made here moves, bends and is covered: every vertex of the mesh lies where it is, within 2 px; what covers it is told.
use pn_vision::image::{Gray, Pyramid};
use pn_vision::surface::{CELLS, MAP, Mesh, Tracker};
use std::sync::Arc;

const W: usize = 1280;
const H: usize = 720;
fn hash(x: i64, y: i64, s: u64) -> f64 {
    let mut v = (x as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ (y as u64).wrapping_mul(0xC2B2_AE3D_27D4_EB4F) ^ s.wrapping_mul(0x1656_67B1_9E37_79F9);
    v ^= v >> 29;
    v = v.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    v ^= v >> 32;
    (v & 0xffff) as f64 / 65535.0
}
fn noise(x: f64, y: f64, s: u64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let f = |t: f64| t * t * (3.0 - 2.0 * t);
    let (u, v) = (f(x - i), f(y - j));
    let h = |a: i64, b: i64| hash(i as i64 + a, j as i64 + b, s);
    (h(0, 0) * (1.0 - u) + h(1, 0) * u) * (1.0 - v) + (h(0, 1) * (1.0 - u) + h(1, 1) * u) * v
}
/// Where a place (0..1) of the cloth is at a moment, px.
#[derive(Copy, Clone)]
struct Cloth {
    wave: f64,
    go: f64,
    turn: f64,
}
impl Cloth {
    fn at(&self, u: f64, v: f64, t: f64) -> [f64; 2] {
        let (x, y) = (300.0 + 620.0 * u, 140.0 + 420.0 * v);
        let p = t * 0.22;
        let (dx, dy) = (
            self.wave * (12.0 * ((v * 5.0 + p).sin() - (v * 5.0).sin()) + 7.0 * ((u * 6.0 + v * 4.0 - 1.3 * p).sin() - (u * 6.0 + v * 4.0).sin())),
            self.wave * (10.0 * ((u * 6.5 + 1.2 * p).sin() - (u * 6.5).sin()) + 5.0 * ((v * 8.0 - p).cos() - (v * 8.0).cos())),
        );
        let (x, y) = (x + dx - 610.0, y + dy - 350.0);
        let a = self.turn * t;
        [610.0 + x * a.cos() - y * a.sin() + self.go * t * 2.1, 350.0 + x * a.sin() + y * a.cos() - self.go * t * 0.8]
    }
    fn back(&self, p: [f64; 2], t: f64) -> Option<[f64; 2]> {
        let mut uv = [(p[0] - 300.0 - self.go * t * 2.1) / 620.0, (p[1] - 140.0 + self.go * t * 0.8) / 420.0];
        for _ in 0..12 {
            let q = self.at(uv[0], uv[1], t);
            let e = 1e-4;
            let (a, b) = (self.at(uv[0] + e, uv[1], t), self.at(uv[0], uv[1] + e, t));
            let j = [(a[0] - q[0]) / e, (b[0] - q[0]) / e, (a[1] - q[1]) / e, (b[1] - q[1]) / e];
            let det = j[0] * j[3] - j[1] * j[2];
            let d = [p[0] - q[0], p[1] - q[1]];
            uv = [uv[0] + (j[3] * d[0] - j[1] * d[1]) / det, uv[1] + (j[0] * d[1] - j[2] * d[0]) / det];
            if d[0].hypot(d[1]) < 1e-3 {
                break;
            }
        }
        (uv[0] > -0.01 && uv[1] > -0.01 && uv[0] < 1.01 && uv[1] < 1.01).then_some(uv)
    }
}
fn weave(u: f64, v: f64) -> f64 {
    let (x, y) = (u * 620.0, v * 420.0);
    0.2 + 0.5 * (0.5 * noise(x / 26.0, y / 26.0, 3) + 0.3 * noise(x / 11.0, y / 11.0, 4) + 0.2 * noise(x / 5.0, y / 5.0, 5))
}
/// A bar that goes over the cloth.
fn bar(x: f64, y: f64, t: f64) -> bool {
    let c = 160.0 + 24.0 * t;
    (x - c - 0.2 * (y - 360.0)).abs() < 55.0
}
fn picture(c: Cloth, t: f64, covered: bool, shade: f64) -> Arc<Pyramid> {
    folded(c, t, covered, shade, 5.0)
}
/// Folds so many across.
fn folded(c: Cloth, t: f64, covered: bool, shade: f64, many: f64) -> Arc<Pyramid> {
    let g = Gray::from_fn(W, H, |x, y| {
        let grain = (hash(x as i64, y as i64, 900 + t as u64) - 0.5) * 0.012;
        if covered && bar(x, y, t) {
            return 0.75 + 0.1 * noise(x / 9.0 - t * 3.0, y / 9.0, 77) + grain;
        }
        match c.back([x, y], t).filter(|u| (0.0..=1.0).contains(&u[0]) && (0.0..=1.0).contains(&u[1])) {
            Some(u) => weave(u[0], u[1]) * (1.0 + shade * ((u[0] * many + t * 0.2).sin() - (u[0] * many).sin())) + grain,
            None => 0.1 + 0.2 * noise(x / 40.0, y / 40.0, 11) + grain,
        }
    });
    Arc::new(Pyramid::build(g, 5))
}
/// Errors of the vertices, px: mean and largest, of those that are seen.
fn error(m: &Mesh, c: Cloth, t: f64, covered: bool) -> (f64, f64) {
    let (mut s, mut n, mut most) = (0.0, 0.0, 0.0f64);
    for (i, p) in m.p.iter().enumerate() {
        let q = c.at((i % (CELLS + 1)) as f64 / CELLS as f64, (i / (CELLS + 1)) as f64 / CELLS as f64, t);
        // (a mark that is seen is 8 px around: beside the bar there are none)
        if covered && [-24.0, 0.0, 24.0].iter().any(|d| bar(q[0] + d, q[1], t)) {
            continue;
        }
        // what is covered on all sides is where its surroundings would take it, and says that it is not sure
        if covered && m.sure[i] < 0.5 {
            continue;
        }
        let e = (p[0] as f64 * W as f64 - q[0]).hypot(p[1] as f64 * H as f64 - q[1]);
        s += e;
        n += 1.0;
        most = most.max(e)
    }
    (s / n, most)
}
fn quad(c: Cloth) -> [[f32; 2]; 4] {
    [[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]].map(|u| {
        let p = c.at(u[0], u[1], 0.0);
        [(p[0] / W as f64) as f32, (p[1] / H as f64) as f32]
    })
}
#[test]
fn every_vertex_lies_where_the_cloth_is() {
    let cases = [
        ("waves", Cloth { wave: 1.0, go: 0.0, turn: 0.0 }, false, 0.0),
        ("goes and turns", Cloth { wave: 0.6, go: 1.0, turn: 0.004 }, false, 0.0),
        ("folds that shade", Cloth { wave: 1.2, go: 0.3, turn: 0.0 }, false, 0.22),
        ("covered by a bar", Cloth { wave: 0.8, go: 0.2, turn: 0.0 }, true, 0.1),
    ];
    let mut bad = vec![];
    for (name, c, covered, shade) in cases {
        let mut t = Tracker::new(picture(c, 0.0, covered, shade), quad(c)).unwrap();
        println!("{name}: {} marks", t.marks());
        let (mut worst, mut mean) = (0.0f64, 0.0f64);
        for k in 1..=36 {
            let m = t.step(picture(c, k as f64, covered, shade));
            let (a, b) = error(&m, c, k as f64, covered);
            (worst, mean) = (worst.max(b), mean.max(a));
            if k % 12 == 0 {
                println!("  {k}: mean {a:.2} px, largest {b:.2}")
            }
        }
        println!("{name}: mean {mean:.2}, largest {worst:.2} px");
        if worst > 2.0 {
            bad.push((name, worst))
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
#[test]
fn what_covers_the_surface_is_told() {
    let c = Cloth { wave: 0.8, go: 0.2, turn: 0.0 };
    let mut t = Tracker::new(picture(c, 0.0, true, 0.1), quad(c)).unwrap();
    let (mut low, mut free) = (1.0f64, 0.0f64);
    for k in 1..=30 {
        let m = t.step(picture(c, k as f64, true, 0.1));
        // the bar was there in the first picture too: what it covered then is not known
        let (mut i, mut u, mut other, mut n) = (0.0, 0.0, 0.0, 0.0);
        for (at, v) in m.hidden.v.iter().enumerate() {
            let (x, y) = (((at % MAP) as f64 + 0.5) / MAP as f64, ((at / MAP) as f64 + 0.5) / MAP as f64);
            let first = c.at(x, y, 0.0);
            if bar(first[0] - 12.0, first[1], 0.0) || bar(first[0] + 12.0, first[1], 0.0) {
                continue;
            }
            let p = c.at(x, y, k as f64);
            let (a, b) = (*v as f64 / 255.0, bar(p[0], p[1], k as f64) as u8 as f64);
            i += a.min(b);
            u += a.max(b);
            if b == 0.0 && !bar(p[0] - 14.0, p[1], k as f64) && !bar(p[0] + 14.0, p[1], k as f64) {
                other += a;
                n += 1.0
            }
        }
        if k >= 8 {
            low = low.min(i / u);
        }
        free = free.max(other / n);
        if k % 10 == 0 {
            println!("{k}: {:.3} of it, {:.3} of the rest", i / u, other / n)
        }
    }
    println!("least {low:.3}, of what is free {free:.3}");
    assert!(low > 0.7 && free < 0.03, "{low} {free}");
    // folds that come to shade it cover nothing
    for (shade, many) in [(0.1, 9.0), (0.1, 13.0)] {
        let mut t = Tracker::new(folded(c, 0.0, false, shade, many), quad(c)).unwrap();
        let mut most = 0.0f64;
        for k in 1..=16 {
            let m = t.step(folded(c, k as f64, false, shade, many));
            most = most.max(m.hidden.v.iter().map(|v| *v as f64 / 255.0).sum::<f64>() / m.hidden.v.len() as f64)
        }
        println!("folds {shade} {many}: {most:.4} taken for what covers it");
        assert!(most < 0.02, "{shade} {many}: {most}");
    }
}
#[test]
fn what_has_nothing_to_follow_says_so() {
    let flat = Arc::new(Pyramid::build(Gray::from_fn(W, H, |_, _| 0.5), 5));
    let e = Tracker::new(flat, quad(Cloth { wave: 0.0, go: 0.0, turn: 0.0 })).err().map(|e| e.to_string()).unwrap_or_default();
    assert!(e.contains("too little to follow"), "{e}");
}
