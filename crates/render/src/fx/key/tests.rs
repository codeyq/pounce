//! Keys of known shapes: what growing and shrinking by a radius makes of them is known too.
use super::*;

struct Key {
    w: usize,
    h: usize,
    v: Vec<f32>,
}
impl Key {
    /// Of the middle of each pixel.
    fn of(w: usize, h: usize, f: impl Fn(f64, f64) -> f64) -> Key {
        let v = (0..w * h).map(|i| half::f16::from_f64(f((i % w) as f64 + 0.5, (i / w) as f64 + 0.5)).to_f32()).collect();
        Key { w, h, v }
    }
    fn at(&self, x: i32, y: i32) -> f32 {
        self.v[y.clamp(0, self.h as i32 - 1) as usize * self.w + x.clamp(0, self.w as i32 - 1) as usize]
    }
    /// Bilinear; (0.5, 0.5) is the middle of the first pixel.
    fn between(&self, x: f64, y: f64) -> f64 {
        let (x, y) = (x - 0.5, y - 0.5);
        let (i, j) = (x.floor() as i32, y.floor() as i32);
        let (a, b) = (x - i as f64, y - j as f64);
        let p = |i, j| self.at(i, j) as f64;
        (p(i, j) * (1.0 - a) + p(i + 1, j) * a) * (1.0 - b) + (p(i, j + 1) * (1.0 - a) + p(i + 1, j + 1) * a) * b
    }
    fn area(&self) -> f64 {
        self.v.iter().map(|v| *v as f64).sum()
    }
    /// Largest difference between two keys.
    fn off(&self, o: &Key) -> f32 {
        self.v.iter().zip(&o.v).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max)
    }
    fn same_bits(&self, o: &Key) -> bool {
        self.v.iter().zip(&o.v).all(|(a, b)| a.to_bits() == b.to_bits())
    }
    /// Distance from (x, y) to where the key is 1/2, along a direction.
    fn reaches(&self, x: f64, y: f64, a: f64, from: f64) -> f64 {
        let at = |d: f64| self.between(x + d * a.cos(), y + d * a.sin());
        let (mut lo, mut d) = (from, from);
        while at(d) > 0.5 {
            (lo, d) = (d, d + 0.25)
        }
        let mut hi = d;
        for _ in 0..30 {
            let m = (lo + hi) / 2.0;
            if at(m) > 0.5 { lo = m } else { hi = m }
        }
        hi
    }
}
/// An edge of so many pixels around the outline: `d` is the distance to that, positive outside.
fn soft(d: f64, width: f64) -> f64 {
    (0.5 - d / width).clamp(0.0, 1.0)
}
/// Runs `f` on a key of a timeline of `lines` lines. Is it the same texture?
fn run(k: &Key, lines: u32, f: impl FnOnce(&mut Ctx, &Tex) -> Result<Tex>) -> (Key, bool) {
    let q = &gpu().main;
    let mut p = Project::default();
    let s = p.add_sequence(Sequence { width: lines * k.w as u32 / k.h as u32, height: lines, ..Default::default() });
    let p = Arc::new(p);
    let plan = Plan::build(&p, p.seq(s).unwrap(), Time::ZERO, &RenderOpts::new(k.w as u32, k.h as u32));
    let frames = |_: &Need| None;
    let env = Env { plan: &plan, frames: &frames, q, below: None };
    let px: Vec<half::f16> = k.v.iter().map(|v| half::f16::from_f32(*v)).collect();
    let t = q.texture_from(k.w as u32, k.h as u32, fmt::R16F, bytemuck::cast_slice(&px));
    let mut cmd = q.cmd("key");
    let out = f(&mut Ctx::new(&mut cmd, &env, Time::ZERO, space("rec709")), &t).unwrap();
    assert_eq!((out.width(), out.height(), out.format()), (t.width(), t.height(), t.format()));
    let b = q.buffer(k.w * k.h * 2);
    cmd.copy_to_buffer(&out, &b);
    cmd.commit().wait().unwrap();
    let v = b.read::<half::f16>(0, k.w * k.h).into_iter().map(|v| v.to_f32()).collect();
    (Key { w: k.w, h: k.h, v }, out.ptr_eq(&t))
}
fn grown(k: &Key, px: f32) -> Key {
    run(k, k.h as u32, |c, t| grow(c, t, px)).0
}
fn disc_key(w: usize, h: usize, r: f64, width: f64) -> Key {
    let (x0, y0) = (w as f64 / 2.0 + 0.3, h as f64 / 2.0 - 0.2);
    Key::of(w, h, |x, y| soft((x - x0).hypot(y - y0) - r, width))
}
/// With parts of a pixel, across the places where the first disc ends and the rings begin.
const RADII: [f32; 18] = [0.1, 0.25, 0.5, 0.75, 1.0, 1.41, 2.0, 2.5, 3.3, 5.0, 8.0, 12.75, 20.0, 30.9, 31.5, 40.0, 64.0, 100.0];
/// What a class of edges may be off, pixels: (width of the edge, searched whole, with rings). An edge of one pixel that is given by the middles of pixels
/// wanders by 0.11 px between them, so the most of it lies a little outside.
#[derive(Default)]
struct Worst(std::collections::BTreeMap<(u32, bool), f64>);
impl Worst {
    fn add(&mut self, width: f64, px: f32, e: f64) {
        let w = self.0.entry((width as u32, px.abs() > WHOLE)).or_default();
        *w = w.max(e.abs())
    }
    fn within(&self, what: &str, limits: &[(u32, f64, f64)]) {
        let mut over = vec![];
        for ((width, rings), e) in &self.0 {
            let l = limits.iter().find(|l| l.0 == *width).unwrap();
            let l = if *rings { l.2 } else { l.1 };
            let line = format!("{what}: edge of {width} px{}: {e:.4}, limit {l}", if *rings { ", rings" } else { "" });
            println!("{line}");
            if *e >= l {
                over.push(line)
            }
        }
        assert!(over.is_empty(), "{over:#?}");
    }
}

#[test]
fn zero_is_the_key_itself() {
    let k = disc_key(64, 48, 14.0, 5.0);
    for f in [0.0f32, -0.0] {
        let (o, same) = run(&k, 48, |c, t| grow(c, t, f));
        assert!(same && o.same_bits(&k), "grow {f}");
    }
    let (o, same) = run(&k, 48, |c, t| levels(c, t, 0.0, 1.0));
    assert!(same && o.same_bits(&k), "levels");
}
/// A disc becomes a disc of the radius plus px, in area and in every direction.
#[test]
fn discs_move_by_the_radius() {
    let (mut area, mut round) = (Worst::default(), Worst::default());
    for width in [1.0, 2.0, 4.0] {
        for r in [12.3, 60.0, 110.0] {
            let k = disc_key(460, 460, r, width);
            for px in RADII.into_iter().flat_map(|p| [p, -p]).filter(|p| r + *p as f64 > 4.0) {
                let (o, want) = (grown(&k, px), r + px as f64);
                // the area of an edge that falls linearly across `width`
                area.add(width, px, (o.area() / std::f64::consts::PI - width * width / 12.0).sqrt() - want);
                for i in 0..64 {
                    let a = i as f64 / 64.0 * std::f64::consts::TAU;
                    round.add(width, px, o.reaches(230.3, 229.8, a, 0.0) - want)
                }
            }
        }
    }
    area.within("radius by the area", &[(1, 0.14, 0.25), (2, 0.07, 0.13), (4, 0.04, 0.06)]);
    round.within("radius in a direction", &[(1, 0.2, 0.3), (2, 0.085, 0.125), (4, 0.047, 0.057)]);
}
/// An edge of any direction moves by px, and a soft one keeps its width.
#[test]
fn straight_edges_move_by_the_radius() {
    let n = 320usize;
    let (mid, mut moved, mut wide) = (n as f64 / 2.0, Worst::default(), Worst::default());
    // smooth weight, so that the frame does not matter
    let weight = |x: f64, y: f64| (-((x - mid).powi(2) + (y - mid).powi(2)) / (2.0 * 18.0f64.powi(2))).exp();
    for width in [1.0, 4.0, 20.0] {
        for a in [0.0, 10.0, 22.5, 45.0, 60.0, 77.0, 90.0, 135.0, 200.0, 315.0] {
            let (s, c) = f64::to_radians(a).sin_cos();
            let edge = move |at: f64| move |x: f64, y: f64| soft((x - mid) * c + (y - mid) * s - at, width);
            let k = Key::of(n, n, edge(0.17));
            for px in RADII.into_iter().filter(|p| *p < 70.0).flat_map(|p| [p, -p]) {
                let (o, want) = (grown(&k, px), Key::of(n, n, edge(0.17 + px as f64)));
                let (mut more, mut line) = (0.0, 0.0);
                for i in 0..n * n {
                    let (x, y) = ((i % n) as f64 + 0.5, (i / n) as f64 + 0.5);
                    let w = weight(x - px as f64 * c, y - px as f64 * s);
                    more += w * (o.v[i] - want.v[i]) as f64;
                    // the weight of the line that the edge is
                    let d = (x - mid) * c + (y - mid) * s - 0.17 - px as f64;
                    line += w * (-d * d / 2.0).exp() / std::f64::consts::TAU.sqrt();
                }
                moved.add(width, px, more / line);
                if width >= 4.0 {
                    // from 0.9 to 0.1 across the edge, at nine places of it
                    let across = |k: &Key, j: i32, v: f64| {
                        let (x, y) = (mid + px as f64 * c - s * j as f64 * 1.7, mid + px as f64 * s + c * j as f64 * 1.7);
                        let (mut lo, mut hi) = (-width, width + 1.0);
                        for _ in 0..40 {
                            let m = (lo + hi) / 2.0;
                            if k.between(x + m * c, y + m * s) > v { lo = m } else { hi = m }
                        }
                        lo
                    };
                    for j in -4..=4 {
                        let is = across(&o, j, 0.1) - across(&o, j, 0.9);
                        wide.add(width, px, is / (0.8 * width) - 1.0)
                    }
                }
            }
        }
    }
    moved.within("a straight edge", &[(1, 0.17, 0.26), (4, 0.042, 0.07), (20, 0.018, 0.027)]);
    // from 0.9 to 0.1, as a share of what it was
    wide.within("width of an edge", &[(4, 0.14, 0.23), (20, 0.002, 0.004)]);
}
/// Distance to a rectangle with round corners.
fn rounded(x: f64, y: f64, half: [f64; 2], r: f64) -> f64 {
    let (a, b) = (x.abs() - half[0] + r, y.abs() - half[1] + r);
    a.max(0.0).hypot(b.max(0.0)) + a.max(b).min(0.0) - r
}
/// Round corners stay round: the radius of a corner grows and shrinks with the key, and a sharp one gets the radius it grows by.
#[test]
fn corners_stay_round() {
    let mut worst = 0.0f64;
    for (corner, px) in
        [(12.0, 6.0f32), (12.0, -6.0), (12.0, -9.5), (4.0, 20.0), (2.0, 9.0), (2.0, 3.3), (30.0, -25.0), (2.0, 45.0), (0.0, 9.0)]
    {
        let o = grown(&Key::of(320, 280, |x, y| soft(rounded(x - 160.3, y - 139.7, [60.0, 45.0], corner), 1.0)), px);
        let (mut most, mut least) = (f64::MIN, f64::MAX);
        for (sx, sy) in [(1.0, 1.0), (-1.0, 1.0), (1.0, -1.0), (-1.0, -1.0)] {
            // the middle of the round corner
            let (x, y) = (160.3 + sx * (60.0 - corner), 139.7 + sy * (45.0 - corner));
            for i in 0..=12 {
                let a = i as f64 / 24.0 * std::f64::consts::PI;
                let e = o.reaches(x, y, f64::atan2(sy * a.sin(), sx * a.cos()), 0.0) - corner - px as f64;
                (most, least) = (most.max(e), least.min(e))
            }
        }
        println!("corner {corner} px {px:+.2}: radius {least:+.3} to {most:+.3}");
        // a sharp corner of a key that is given by the middles of pixels has been cut by half a pixel already
        worst = worst.max(most.max(-least) - if corner == 0.0 { 0.4 } else { 0.0 })
    }
    assert!(worst < 0.25, "{worst:.3}");
}
/// Flat parts keep their value to the last bit, also grey ones, also next to an edge; all values there are.
#[test]
fn plateaus_keep_their_values() {
    let step = |x: f64, y: f64| {
        let i = (x / 40.0) as usize + 6 * (y / 40.0) as usize;
        [0.0, 0.1, 0.25, 1.0 / 3.0, 0.5, 0.6180339, 0.7, 0.8, 0.9, 0.99, 1.0, 0.05][i % 12]
    };
    let k = Key::of(240, 160, step);
    for px in [0.3f32, 1.0, 2.5, 7.3, 14.0] {
        for px in [px, -px] {
            let o = grown(&k, px);
            let reach = px.abs().ceil() as i32 + 1;
            let mut inner = 0;
            for y in 0..160i32 {
                for x in 0..240i32 {
                    let v = k.at(x, y);
                    // everything in reach is that value
                    let flat =
                        [(-reach, -reach), (reach, -reach), (-reach, reach), (reach, reach)].iter().all(|d| k.at(x + d.0, y + d.1) == v);
                    if flat {
                        inner += 1;
                        assert!(o.at(x, y).to_bits() == v.to_bits(), "px {px} at {x},{y}: {} was {v}", o.at(x, y));
                    }
                    // and there is no value that was not there
                    let (a, b) = (0.0, 1.0);
                    assert!((a..=b).contains(&o.at(x, y)));
                }
            }
            assert!(inner > 2000, "{inner}");
        }
    }
    // an edge in the same tile, all values on one side
    for i in 0..64 {
        let v = half::f16::from_f32(i as f32 / 63.0 * 0.97 + 0.0123).to_f32();
        let k = Key::of(40, 24, |x, _| if x < 20.0 { v as f64 } else { 0.0 });
        let o = grown(&k, 1.7);
        assert!((0..24).all(|y| (0..19).all(|x| o.at(x, y).to_bits() == v.to_bits())), "{v}");
        let o = grown(&k, -1.7);
        assert!((0..24).all(|y| (0..17).all(|x| o.at(x, y).to_bits() == v.to_bits())), "{v}");
    }
}
/// Shrink and grow take out what is thinner than the disc and give back what is not; grow and shrink fill it.
#[test]
fn opening_and_closing() {
    for a in [0.0, 30.0, 45.0, 90.0] {
        let (s, c) = f64::to_radians(a).sin_cos();
        let line = |thick: f64| Key::of(160, 160, move |x, y| soft(((x - 80.2) * c + (y - 79.9) * s).abs() - thick / 2.0, 1.0));
        let inner = |k: &Key| Key { w: 60, h: 60, v: (0..3600).map(|i| k.at(50 + i % 60, 50 + i / 60)).collect() };
        for r in [2.0f32, 3.0, 5.5, 14.0] {
            // an edge of a pixel, and what lies between pixels, on both sides
            let (thin, thick) = (2.0 * r as f64 - 3.0, 2.0 * r as f64 + 4.0);
            let open = |k: &Key| inner(&grown(&grown(k, -r), r));
            let close = |k: &Key| inner(&grown(&grown(k, r), -r));
            assert!(open(&line(thin)).v.iter().all(|v| *v == 0.0), "{a} degrees, {r}: a line of {thin} px stays");
            let e = open(&line(thick)).off(&inner(&line(thick)));
            println!("OPEN {a} r {r}: {e:.3}");
            // between pixels twice: the edge of a pixel is a little softer, where it was
            assert!(e < 0.3, "{a} degrees, {r}: a line of {thick} px is changed by {e}");
            let moved = (open(&line(thick)).area() - inner(&line(thick)).area()).abs() / (2.0 * 60.0 / s.abs().max(c.abs()));
            assert!(moved < 0.1, "{a} degrees, {r}: the edges of a line of {thick} px move by {moved}");
            let not = |k: Key| Key { v: k.v.iter().map(|v| 1.0 - v).collect(), ..k };
            assert!(close(&not(line(thin))).v.iter().all(|v| *v == 1.0), "{a} degrees, {r}: a gap of {thin} px stays");
            let e = close(&not(line(thick))).off(&inner(&not(line(thick))));
            assert!(e < 0.3, "{a} degrees, {r}: a gap of {thick} px is changed by {e}");
        }
    }
    // a speck, a hole
    let dot = |r: f64, on: f64| {
        Key::of(60, 60, move |x, y| {
            let v = soft((x - 30.4).hypot(y - 29.7) - r, 1.0);
            if on > 0.5 { v } else { 1.0 - v }
        })
    };
    assert!(grown(&dot(0.7, 1.0), -1.0).v.iter().all(|v| *v < 0.02), "a speck stays");
    assert!(grown(&dot(0.7, 0.0), 1.0).v.iter().all(|v| *v > 0.98), "a hole stays");
}
/// More is never less, and there is no step: not where pixels enter, not where the next disc begins.
#[test]
fn continuous_and_monotonic() {
    let k = disc_key(160, 160, 40.0, 1.0);
    let (mut last, mut jump) = (None::<(f32, Key)>, 0.0f64);
    let mut px = -8.0f32;
    while px <= 8.0 {
        let o = grown(&k, px);
        if let Some((p, l)) = &last {
            assert!(o.v.iter().zip(&l.v).all(|(a, b)| a >= b), "{p} to {px}: less");
            let moved = (o.area() / std::f64::consts::PI).sqrt() - (l.area() / std::f64::consts::PI).sqrt();
            assert!(moved > 0.0, "{p} to {px}: {moved}");
            jump = jump.max((moved - (px - p) as f64).abs());
        }
        last = Some((px, o));
        px += 0.0625
    }
    println!("STEP {jump:.4}");
    assert!(jump < 0.03, "{jump}");
    for at in [0.0f32, 1.0, 1.4142135, 2.0, 3.0, 5.0, 30.0, WHOLE, 2.0 * WHOLE] {
        for s in [1.0, -1.0] {
            let (a, b) = (grown(&k, s * (at - 0.004)), grown(&k, s * (at + 0.004)));
            assert!(a.off(&b) < 0.04, "around {}: {}", s * at, a.off(&b));
        }
    }
}
/// The same look whatever the preview: half and double size show the picture of the full one.
#[test]
fn the_same_at_every_size() {
    // a timeline of 360 lines
    let shape = |k: usize| {
        let f = k as f64 / 4.0;
        Key::of(90 * k, 90 * k, move |x, y| {
            let (x, y) = (x / f, y / f);
            let a = (x - 130.0).hypot(y - 150.0) - 70.0;
            let b = rounded(x - 240.0, y - 220.0, [60.0, 40.0], 8.0);
            soft(a.min(b) * f, 1.0)
        })
    };
    for px in [0.7f32, 3.0, 6.5, 14.0, 30.0] {
        for px in [px, -px] {
            let at = |k: usize| run(&shape(k), 360, |c, t| grow(c, t, px)).0;
            let full = at(4);
            let moved = |o: &Key| ((o.area() / (o.w * o.h) as f64 - full.area() / (360.0 * 360.0)) * 360.0 * 360.0) / 700.0;
            let (half, double) = (at(2), at(8));
            // what the outline of the two shapes is long, about
            println!("SIZE px {px:+.1}: half {:+.4} px, double {:+.4} px", moved(&half), moved(&double));
            assert!(moved(&half).abs() < 0.07 && moved(&double).abs() < 0.045, "{px}: {} {}", moved(&half), moved(&double));
            // the full picture reduced to the half
            let small = Key {
                w: 180,
                h: 180,
                v: (0..180 * 180)
                    .map(|i| {
                        let (x, y) = ((i % 180) as i32 * 2, (i / 180) as i32 * 2);
                        (full.at(x, y) + full.at(x + 1, y) + full.at(x, y + 1) + full.at(x + 1, y + 1)) / 4.0
                    })
                    .collect(),
            };
            let e = half.v.iter().zip(&small.v).map(|(a, b)| (a - b).powi(2) as f64).sum::<f64>() / (180.0 * 180.0);
            assert!(e.sqrt() < 0.02, "{px}: {}", e.sqrt());
        }
    }
}
/// The border of the frame neither eats nor feeds a key.
#[test]
fn the_border_is_no_edge() {
    let full = Key::of(50, 40, |_, _| 1.0);
    assert!(grown(&full, -6.0).same_bits(&full) && grown(&full, 6.0).same_bits(&full));
    let k = Key::of(80, 60, |x, _| soft(x - 30.4, 1.0));
    for px in [5.0f32, -5.0, 20.0, -20.0] {
        let o = grown(&k, px);
        (0..60).for_each(|y| (0..80).for_each(|x| assert!(o.at(x, y) == o.at(x, 30), "{px} at {x},{y}")));
    }
    // touches all four corners
    let k = Key::of(64, 64, |x, y| soft((x - 32.0).hypot(y - 32.0) - 20.0, 1.0));
    let not = Key { v: k.v.iter().map(|v| 1.0 - v).collect(), w: 64, h: 64 };
    let o = grown(&not, -4.0);
    for (x, y) in [(0, 0), (63, 0), (0, 63), (63, 63)] {
        assert!(o.at(x, y) == 1.0);
    }
}
/// The definition: the largest (smallest) value of the interpolated key within the disc. Looked for without rows, tiles, rings or chosen points.
fn reference(k: &Key, x: i32, y: i32, r: f64, min: bool) -> f32 {
    let more = |a: f64, b: f64| if min { a.min(b) } else { a.max(b) };
    let n = r.floor() as i32;
    let mut v = k.at(x, y) as f64;
    for j in -n..=n {
        for i in -n..=n {
            if (i * i + j * j) as f64 <= r * r {
                v = more(v, k.at(x + i, y + j) as f64)
            }
        }
    }
    let m = ((r * 64.0) as usize).clamp(256, 1600);
    for i in 0..m {
        let a = i as f64 / m as f64 * std::f64::consts::TAU;
        let (px, py) = (x as f64 + 0.5 + r * a.cos(), y as f64 + 0.5 + r * a.sin());
        v = more(v, k.between(px.clamp(0.5, k.w as f64 - 0.5), py.clamp(0.5, k.h as f64 - 0.5)))
    }
    v as f32
}
#[test]
fn gpu_agrees_with_the_definition() {
    let mut g = 0x9e37u32;
    let mut next = move || {
        g = g.wrapping_mul(1664525).wrapping_add(1013904223);
        (g >> 8) as f64 / (1 << 24) as f64
    };
    let noise: Vec<f64> = (0..100 * 76).map(|_| next()).collect();
    let dots: Vec<(f64, f64, f64, f64)> =
        (0..14).map(|_| (next() * 100.0, next() * 76.0, 1.0 + next() * 9.0, 0.3 + 0.7 * next())).collect();
    // shapes of different greys with soft and hard edges, flat parts between them, specks, and noise in one corner
    let shapes = |x: f64, y: f64| dots.iter().map(|d| d.3 * soft((x - d.0).hypot(y - d.1) - d.2, 1.0 + d.2 * 0.3)).fold(0.0, f64::max);
    let soft_key = Key::of(100, 76, shapes);
    let hard_key = Key::of(100, 76, |x, y| {
        let (i, j) = (x as usize, y as usize);
        let n = noise[j * 100 + i];
        if i > 70 && j > 44 {
            n
        } else if n > 0.998 {
            1.0
        } else {
            shapes(x, y)
        }
    });
    // rings take the largest of what lies between pixels anew
    for (what, k, whole, rings) in
        [("shapes", &soft_key, (0.012, 0.003), (0.07, 0.006)), ("specks and noise", &hard_key, (0.05, 0.007), (0.2, 0.02))]
    {
        for r in [0.3f32, 0.75, 1.0, 1.6, 2.25, 3.0, 5.5, 9.3, 16.0, 31.0, 34.0] {
            for px in [r, -r] {
                let o = grown(k, px);
                let (mut worst_tile, mut sum, mut flat) = (0.0f32, 0.0f64, 0);
                for ty in 0..76usize.div_ceil(8) {
                    for tx in 0..100usize.div_ceil(8) {
                        let (mut e, mut lo, mut hi) = (0.0f32, f32::MAX, f32::MIN);
                        for y in ty * 8..(ty * 8 + 8).min(76) {
                            for x in tx * 8..(tx * 8 + 8).min(100) {
                                let want = reference(k, x as i32, y as i32, r as f64, px < 0.0);
                                e = e.max((o.at(x as i32, y as i32) - want).abs());
                                (lo, hi) = (lo.min(want), hi.max(want));
                            }
                        }
                        worst_tile = worst_tile.max(e);
                        sum += e as f64;
                        if lo == hi {
                            flat += 1;
                            assert!(e == 0.0 || r > WHOLE, "px {px} tile {tx},{ty}: flat, off by {e}")
                        }
                    }
                }
                let mean = sum / (76usize.div_ceil(8) * 100usize.div_ceil(8)) as f64;
                println!("TILES {what} px {px:+.2}: worst tile {worst_tile:.4}, mean of the worst of all {mean:.4}, {flat} flat");
                let limit = if r <= WHOLE { whole } else { rings };
                assert!(worst_tile < limit.0 && mean < limit.1, "{what} px {px}: {worst_tile} {mean}");
            }
        }
    }
}
#[test]
fn levels_of_the_key() {
    let k = Key::of(101, 8, |x, _| (x - 0.5) / 100.0);
    for (low, high) in [(0.1f32, 0.9f32), (0.0, 0.5), (0.5, 1.0), (0.3, 0.31)] {
        let o = run(&k, 8, |c, t| levels(c, t, low, high)).0;
        for (a, b) in k.v.iter().zip(&o.v) {
            let want = ((a - low) / (high - low)).clamp(0.0, 1.0);
            assert!((b - want).abs() < 1e-3, "{low} {high}: {a} is {b}, not {want}");
            assert!(*a > low || *b == 0.0, "{a} is {b}");
            assert!(*a < high || *b == 1.0, "{a} is {b}");
        }
    }
    for (low, high) in [(0.4f32, 0.4f32), (0.6, 0.2), (1.0, 0.0), (0.0, 0.0)] {
        let o = run(&k, 8, |c, t| levels(c, t, low, high)).0;
        for (a, b) in k.v.iter().zip(&o.v) {
            assert_eq!(*b, if *a > low { 1.0 } else { 0.0 }, "{low} {high}: {a}");
        }
    }
}
/// What is done to a pixel that sees an edge, counted: passes, and texture reads (a gather is one) of the search. Where nothing is in reach it is one read.
fn cost(r: f32) -> (usize, usize) {
    let list = discs(r);
    let first = &list[0];
    let runs = |w: f32| match 2 * w as usize + 1 {
        1 => 1,
        n => (n - 1) / (1 << n.ilog2().min(4)) + 1,
    };
    let rows: usize = first.rows.iter().map(|d| runs(d[1])).sum();
    let built = if first.row > 1 { first.row as usize } else { 0 };
    let search: usize = list.iter().map(|d| 2 + d.outline()).sum();
    // two spreads and the tiles, the rows
    (3 + (built > 0) as usize + list.len(), rows + built + search)
}
#[test]
fn the_cost_is_counted() {
    for (r, passes, reads) in [
        (0.5, 4, 7),
        (1.0, 5, 12),
        (2.0, 5, 26),
        (4.0, 5, 54),
        (8.0, 5, 110),
        (16.0, 5, 207),
        (31.0, 5, 478),
        (62.0, 6, 576),
        (100.0, 7, 674),
    ] {
        let (p, n) = cost(r);
        println!("COST {r} px: {p} passes, {n} reads where an edge is in reach");
        assert!(p <= passes && n <= reads, "{r} px: {p} passes, {n} reads; {passes} and {reads} allowed");
    }
    // how much of a UHD picture that is, at most: a figure of a third of its height and one of two thirds
    for part in [0.33, 0.66] {
        let k = disc_key(3840 / 4, 2160 / 4, 2160.0 / 8.0 * part, 1.0);
        for r in [4.0f32, 16.0, 64.0] {
            let reach = ((r / 4.0 + 2.0) / 8.0).ceil() as i32;
            let tile = |x: i32, y: i32| {
                (0..64).map(|i| k.at(x * 8 + i % 8, y * 8 + i / 8)).fold((f32::MAX, f32::MIN), |m, v| (m.0.min(v), m.1.max(v)))
            };
            let (w, h) = (3840 / 32, 2160 / 32);
            let flat: Vec<(f32, f32)> = (0..w * h).map(|i| tile(i % w, i / w)).collect();
            let busy = (0..w * h).filter(|i| {
                let near = (-reach..=reach).flat_map(|b| (-reach..=reach).map(move |a| (a, b)));
                let m = near.fold((f32::MAX, f32::MIN), |m, (a, b)| {
                    let v = flat[((i / w + b).clamp(0, h - 1) * w + (i % w + a).clamp(0, w - 1)) as usize];
                    (m.0.min(v.0), m.1.max(v.1))
                });
                m.0 != m.1
            });
            println!(
                "COST {r} px, disc of {part} of the height: {:.1} % of the frame sees an edge",
                busy.count() as f64 / (w * h) as f64 * 100.0
            );
        }
    }
}
