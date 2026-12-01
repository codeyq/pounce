//! Dissolves, wipes and moves against formulas and geometry that are written here (trans-dissolve-set, trans-wipe, trans-motion).
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::{PI, TAU};

/// Two clips and the transition between them. `at`: what is rendered at a progress of 0..1.
struct Pair {
    p: ProjectRef,
    s: SequenceRef,
    tr: Transition,
    a: FrameRef,
    b: FrameRef,
}
impl Pair {
    fn new(kind: &str, v: Value, size: (u32, u32), output: &str, a: &Pic, b: &Pic) -> Pair {
        let (p, s) = Setup::new(size.0, size.1).build();
        let mut p = Project::clone(&p);
        p.color.output = output.into();
        let schema = schemas::transition(kind).unwrap_or_else(|| panic!("no transition '{kind}'"));
        let mut tr = Transition { kind: kind.into(), dur: Time::SECOND, ..Default::default() };
        for (k, x) in v.as_object().unwrap() {
            tr.params.set_json(schema, k, x, None).unwrap()
        }
        Pair { p: std::sync::Arc::new(p), s, tr, a: frame_rgba(a), b: frame_rgba(b) }
    }
    fn at(&self, progress: f32, o: &RenderOpts) -> Pic {
        let t = self.s.rate.snap_down(Time::from_secs(1.5 + progress as f64));
        let mut plan = Plan::build(&self.p, &self.s, t, o);
        let Some(Item::Layer(a)) = plan.items.pop() else { panic!("one layer expected") };
        let mut b = a.clone();
        let need = Need { media: 4242, ..plan.needs[0].clone() };
        plan.needs.push(need);
        b.content = Content::Frame { need: 1, blend: None };
        let seed = b.clip.id;
        plan.items.push(Item::Transition { tr: self.tr.clone(), progress, a: Some(a), b: Some(b), matte: None, seed });
        let (a, b) = (self.a.clone(), self.b.clone());
        render_plan(&plan, &move |n: &Need| Some(if n.media == 4242 { b.clone() } else { a.clone() }))
    }
}
fn clear(w: u32, h: u32) -> RenderOpts {
    RenderOpts { transparent: true, ..opts(w, h) }
}
fn ss(a: f64, b: f64, x: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}
const W: u32 = 480;
const H: u32 = 270;
const QUARTERS: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

// ------------------------------------------------------------------ trans-dissolve-set
/// A ramp across (every channel with a run of its own) and one down, turned round.
fn ramps(w: u32, h: u32) -> (Pic, Pic) {
    let (wf, hf) = (w as f32, h as f32);
    let a = Pic::from_fn(w as usize, h as usize, move |_, _, i, _| {
        let x = (i as f32 + 0.5) / wf;
        [x, x * 0.7, 0.1 + x * 0.5, 1.0]
    });
    let b = Pic::from_fn(w as usize, h as usize, move |_, _, _, j| {
        let y = 1.0 - (j as f32 + 0.5) / hf;
        [y * 0.8, y, 0.05 + 0.6 * y, 1.0]
    });
    (a, b)
}
/// Every variant on ramps, at 0, 25, 50, 75 and 100 %, in SDR and HDR, and as a preview of a timeline of twice the size.
#[test]
fn every_dissolve_is_its_formula_on_ramps() {
    for output in ["rec709", "pq", "hlg"] {
        let tf = pn_color::space(output).tf;
        let (dec, enc) = (|v: f32| tf.decode(v as f64), |l: f64| tf.encode(l));
        for (tw, th) in [(W, H), (W * 2, H * 2)] {
            let (ra, rb) = ramps(tw, th);
            let o = clear(W, H);
            // what the ramps are in this output
            let plain = Pair::new("cross_dissolve", json!({}), (tw, th), output, &ra, &rb);
            let (a, b) = (plain.at(0.0, &o), plain.at(1.0, &o));
            let lum = |c: V4| 0.2126 * c[0] as f64 + 0.7152 * c[1] as f64 + 0.0722 * c[2] as f64;
            // the range that "by brightness" uses: of the picture that goes
            let (mut lo, mut hi, mut m, mut v) = (f64::MAX, f64::MIN, 0.0, 0.0);
            for c in &a.px {
                let y = lum(*c);
                (lo, hi, m, v) = (lo.min(y), hi.max(y), m + y, v + y * y)
            }
            let n = a.px.len() as f64;
            let sd = (v / n - (m / n) * (m / n)).sqrt();
            let (lo, hi) = (lo.max(m / n - 2.2 * sd), hi.min(m / n + 2.2 * sd));
            for (kind, v) in [
                ("cross_dissolve", json!({})),
                ("cross_dissolve", json!({"light": "linear"})),
                ("additive_dissolve", json!({})),
                ("film_dissolve", json!({})),
                ("blur_dissolve", json!({})),
                ("luma_fade", json!({})),
                ("luma_fade", json!({"softness": 60, "invert": true})),
                ("non_additive_dissolve", json!({})),
            ] {
                let pair = Pair::new(kind, v.clone(), (tw, th), output, &ra, &rb);
                for k in QUARTERS {
                    let p = k as f64;
                    let got = pair.at(k, &o);
                    if k == 0.0 || k == 1.0 {
                        assert!(got.px == if k == 0.0 { &a } else { &b }.px, "{output} {kind} {v} at {k}: not exactly the picture");
                        continue;
                    }
                    let mix = |x: f32, y: f32, t: f64| x as f64 + (y as f64 - x as f64) * t;
                    let light = |x: f32, y: f32, t: f64| enc(dec(x) * (1.0 - t) + dec(y) * t);
                    // a Gaussian of a ramp is the ramp: away from its ends, where it has to stop, a blur changes nothing
                    let inner = if kind == "blur_dissolve" { 34 } else { 1 };
                    let soft = if kind == "luma_fade" { if v["softness"].is_null() { 0.25 } else { 0.6 } } else { 0.0 };
                    let mut worst = (0.0, 0, 0, [0.0; 3]);
                    for y in inner..H as usize - inner {
                        for x in inner..W as usize - inner {
                            let (ca, cb, g) = (a.at(x, y), b.at(x, y), got.at(x, y));
                            let want: [f64; 3] = std::array::from_fn(|c| match kind {
                                "cross_dissolve" if v["light"].is_null() => mix(ca[c], cb[c], p),
                                "cross_dissolve" | "film_dissolve" => light(ca[c], cb[c], p),
                                // two exposures of one film: the first stays until the second is there
                                "additive_dissolve" => enc(dec(ca[c]) * (1.0 - ss(0.5, 1.0, p)) + dec(cb[c]) * ss(0.0, 0.5, p)),
                                "blur_dissolve" => light(ca[c], cb[c], ss(0.35, 0.65, p)),
                                "luma_fade" => {
                                    let l = ((lum(ca) - lo) / (hi - lo)).clamp(0.0, 1.0);
                                    let first = if v["invert"] == true { l } else { 1.0 - l };
                                    mix(ca[c], cb[c], ss(0.0, 1.0, (p * (1.0 + soft) - first) / soft))
                                }
                                _ => (ca[c] as f64 * (2.0 - 2.0 * p).min(1.0)).max(cb[c] as f64 * (2.0 * p).min(1.0)),
                            });
                            for c in 0..3 {
                                let d = (g[c] as f64 - want[c]).abs();
                                if d > worst.0 {
                                    worst = (d, x, y, want)
                                }
                            }
                            assert!((g[3] - 1.0).abs() < 1e-3, "{output} {kind} {v} at {k}: coverage {}", g[3]);
                        }
                    }
                    let tolerance = match kind {
                        // the range of the brightness is found from 64 x 36 places of the picture
                        "luma_fade" => 0.05,
                        // (the ramp of codes is no ramp any more in HDR: its blur is not quite itself)
                        "blur_dissolve" if output != "rec709" => 8e-3,
                        _ => 3e-3,
                    };
                    let (d, x, y, want) = worst;
                    assert!(d < tolerance, "{output} {tw} {kind} {v} at {k}: off by {d:.4} at {x},{y}: {:?} want {want:?}", got.at(x, y));
                }
            }
        }
    }
}
/// The blur of a blur dissolve is a Gaussian with the sigma it says: 6 % of the height at the full amount, sin(pi p)^1.3 on the way.
#[test]
fn a_blur_dissolve_has_the_blur_it_says() {
    let step = |lo: f32, hi: f32| Pic::from_fn(W as usize, H as usize, move |_, _, i, _| if i < W as i32 / 2 { [lo, lo, lo, 1.0] } else { [hi, hi, hi, 1.0] });
    let (a, b) = (step(0.2, 0.8), step(0.2, 0.8));
    for amount in [50.0, 100.0] {
        let pair = Pair::new("blur_dissolve", json!({"amount": amount}), (W, H), "rec709", &a, &b);
        for k in [0.25f32, 0.5, 0.75] {
            let sigma = amount as f64 / 100.0 * 0.06 * H as f64 * (PI * k as f64).sin().powf(1.3);
            let got = pair.at(k, &clear(W, H));
            for d in [-30i32, -12, -4, 0, 3, 9, 25] {
                let x = (d as f64 + 0.5) / (sigma * 2f64.sqrt());
                let want = 0.2 + 0.6 * 0.5 * (1.0 + erf(x));
                let g = got.at((W as i32 / 2 + d) as usize, 100)[1] as f64;
                assert!((g - want).abs() < 4e-3, "amount {amount} at {k}, {d} px: {g} want {want}");
            }
        }
    }
}
fn erf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    if x < 0.0 { -y } else { y }
}
/// A smooth cut between a ramp and the same ramp moved on is the ramp on its way, at every quarter.
#[test]
fn a_smooth_cut_of_moving_ramps_is_the_ramp_between() {
    for down in [false, true] {
        let ramp = |d: f32| {
            Pic::from_fn(W as usize, H as usize, move |_, _, i, j| {
                let x = if down { (j as f32 + 0.5 - d) / H as f32 } else { (i as f32 + 0.5 - d) / W as f32 };
                let v = 0.15 + 0.7 * x;
                [v, v * 0.8, 0.1 + v * 0.5, 1.0]
            })
        };
        let pair = Pair::new("morph_cut", json!({}), (W, H), "rec709", &ramp(0.0), &ramp(18.0));
        for k in QUARTERS {
            let (got, want) = (pair.at(k, &clear(W, H)), ramp(18.0 * k));
            for y in (20..H as usize - 20).step_by(7) {
                for x in (20..W as usize - 20).step_by(7) {
                    let (g, w) = (got.at(x, y), want.at(x, y));
                    assert!((0..3).all(|c| (g[c] - w[c]).abs() < 6e-3), "{down} at {k}, {x},{y}: {g:?} not {w:?}");
                }
            }
        }
    }
}
/// A smooth cut carries along what moves: a picture that is somewhere else in the second clip is on its way between.
#[test]
fn a_smooth_cut_moves_in_proportion() {
    let pic = |dx: f32| {
        Pic::from_fn(960, 540, move |x, y, _, _| {
            let v = 0.15 + 0.6 * fbm((x - dx) * 7.0 + 20.0, y * 7.0, 4, 3);
            [v, v * 0.9, v * 0.8, 1.0]
        })
    };
    let pair = Pair::new("morph_cut", json!({}), (960, 540), "rec709", &pic(0.0), &pic(0.04));
    for k in [0.25f32, 0.5, 0.75] {
        let (got, want) = (pair.at(k, &clear(960, 540)), pic(0.04 * k));
        let inner = |p: &Pic| p.crop(100, 60, 760, 420);
        let db = psnr(&inner(&got), &inner(&want));
        let dissolve = Pair::new("cross_dissolve", json!({}), (960, 540), "rec709", &pic(0.0), &pic(0.04)).at(k, &clear(960, 540));
        assert!(db > 36.0 && db > psnr(&inner(&dissolve), &inner(&want)) + 10.0, "at {k}: {db:.1} dB");
    }
}
/// trans-jump-smooth: a head that is somewhere else, larger and turned a little after the cut. How much worse the step from frame to frame is than one of ordinary
/// movement (dB): over the whole transition at most half of what the hard cut has.
#[test]
fn a_jump_cut_is_hidden() {
    // a head with eyes and a mouth before a wall; `d`: where it is, its size, its angle
    let head = |d: [f32; 4]| {
        Pic::from_fn(960, 540, move |x, y, _, _| {
            let wall = 0.30 + 0.16 * fbm(x * 2.5 + 3.0, y * 2.5, 3, 8);
            let (u, v) = (x - 0.89 - d[0], y - 0.5 - d[1]);
            let (s, c) = d[3].to_radians().sin_cos();
            let (u, v) = ((u * c + v * s) / d[2], (v * c - u * s) / d[2]);
            let soft = |r: f32| (0.5 - r * 60.0).clamp(0.0, 1.0);
            let face = soft((u / 0.20).hypot(v / 0.28) - 1.0);
            let skin = 0.52 + 0.20 * fbm(u * 9.0 + 7.0, v * 9.0 + 2.0, 4, 5) - 0.12 * (u / 0.2);
            let eye = |ex: f32| soft(((u - ex) / 0.030).hypot((v + 0.06) / 0.016) - 1.0);
            let mouth = soft((u / 0.07).hypot((v - 0.13) / 0.018) - 1.0);
            let k = skin * (1.0 - 0.75 * (eye(-0.08) + eye(0.08)).min(1.0)) * (1.0 - 0.5 * mouth);
            let g = wall + (k - wall) * face;
            [g, g * (1.0 - 0.14 * face), g * (1.0 - 0.28 * face), 1.0]
        })
    };
    let rest = head([0.0, 0.0, 1.0, 0.0]);
    // of frames where a head lies (middle and half size, shares of the frame)
    let face = |d: [f32; 4]| [(0.89 + d[0]) * 9.0 / 16.0, 0.5 + d[1], 0.20 * d[2] * 9.0 / 16.0, 0.28 * d[2]];
    let ordinary = psnr(&rest, &head([0.0022, 0.0012, 1.0, 0.0]));
    for (jump, frames) in [([0.07, 0.02, 1.04, 2.0], 12), ([-0.05, 0.03, 0.97, -3.0], 10), ([0.03, -0.04, 1.0, 4.0], 8)] {
        let next = head(jump);
        let hard = ordinary - psnr(&rest, &next);
        let worst = |kind: &str| {
            let pair = Pair::new(kind, json!({}), (960, 540), "rec709", &rest, &next);
            let mut l = vec![rest.clone()];
            l.extend((1..frames).map(|i| pair.at(i as f32 / frames as f32, &clear(960, 540))));
            l.push(next.clone());
            let d = l.windows(2).map(|w| ordinary - psnr(&w[0], &w[1])).fold(0.0f64, f64::max);
            // and it is a head on the way, not two of them: sharp in the middle
            let m = &l[frames / 2];
            let half = head([jump[0] * 0.5, jump[1] * 0.5, 1.0 + (jump[2] - 1.0) * 0.5, jump[3] * 0.5]);
            (d, psnr(m, &half))
        };
        let (morph, dissolve) = (worst("morph_cut"), worst("cross_dissolve"));
        println!("{jump:?}: an ordinary step {ordinary:.1} dB, the cut {hard:.1} worse, morphed {:.1} worse ({:.1} dB in the middle), dissolved {:.1} ({:.1} dB)", morph.0, morph.1, dissolve.0, dissolve.1);
        assert!(hard > 8.0 && morph.0 <= 0.5 * hard, "{jump:?}: {:.1} of {hard:.1}", morph.0);
        assert!(morph.1 > dissolve.1 + 4.0, "{jump:?}: {:.1} dB, a dissolve {:.1}", morph.1, dissolve.1);
    }
    // what looks like the face stands where the face was: motion alone stays there, with the faces on either side it goes with the face
    let two = |at: f32| {
        // a balloon of the same skin where the head is not
        let a = head([at, 0.0, 1.0, 0.0]);
        let blank = head([9.0, 0.0, 1.0, 0.0]);
        Pic::from_fn(960, 540, move |x, y, i, j| {
            let (u, v) = (x - 0.89 + at, y - 0.5);
            let (m, l) = (a.at(i as usize, j as usize), blank.at(i as usize, j as usize));
            let k = (0.5 - ((u / 0.20).hypot(v / 0.28) - 1.0) * 60.0).clamp(0.0, 1.0);
            let skin = 0.52 + 0.20 * fbm(u * 9.0 + 7.0, v * 9.0 + 2.0, 4, 5) - 0.12 * (u / 0.2);
            std::array::from_fn(|c| if c == 3 { 1.0 } else if at > 0.0 && i < 480 || at < 0.0 && i >= 480 { l[c] + (skin * [1.0, 0.86, 0.72][c] - l[c]) * k } else { m[c] })
        })
    };
    let (a, b, half) = (two(-0.35), two(0.35), head([0.0, 0.0, 1.0, 0.0]));
    let mid = |v: Value| {
        let m = Pair::new("morph_cut", v, (960, 540), "rec709", &a, &b).at(0.5, &clear(960, 540));
        // the head half way, and what is around it
        psnr(&m.crop(440, 160, 80, 220), &half.crop(440, 160, 80, 220))
    };
    let (plain, aware) = (mid(json!({})), mid(json!({"face_a": face([-0.35, 0.0, 1.0, 0.0]), "face_b": face([0.35, 0.0, 1.0, 0.0])})));
    println!("another one like it: the head half way {plain:.1} dB, {aware:.1} dB with its face");
    // (the balloon goes the other way through the same place)
    assert!(aware > 19.0 && aware > plain + 4.0, "{plain:.1} {aware:.1}");
    // faces that are told of a picture that does not move change nothing that is seen
    let still = |v: Value| Pair::new("morph_cut", v, (960, 540), "rec709", &rest, &rest).at(0.5, &clear(960, 540));
    assert!(psnr(&still(json!({"face_a": face([0.0, 0.0, 1.0, 0.0]), "face_b": face([0.0, 0.0, 1.0, 0.0])})), &rest) > 45.0);
}

// ------------------------------------------------------------------ trans-wipe
type P2 = [f64; 2];
fn inside_polygon(v: &[P2], p: P2) -> bool {
    let mut odd = false;
    for i in 0..v.len() {
        let (a, b) = (v[i], v[(i + 1) % v.len()]);
        if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < (b[0] - a[0]) * (p[1] - a[1]) / (b[1] - a[1]) + a[0] {
            odd = !odd
        }
    }
    odd
}
/// Corners on a circle, the first one up; `inner` < 1: a star.
fn corners(n: usize, inner: f64) -> Vec<P2> {
    let mut v = vec![];
    for i in 0..n {
        let a = TAU * i as f64 / n as f64;
        v.push([a.sin(), -a.cos()]);
        if inner < 1.0 {
            let a = a + PI / n as f64;
            v.push([inner * a.sin(), -inner * a.cos()])
        }
    }
    v
}
/// Is a place (about the middle, in heights of the frame, y down) inside of an iris of size 1? `aspect` of the frame.
fn inside_iris(shape: &str, x: f64, y: f64, aspect: f64) -> bool {
    match shape {
        "circle" => x.hypot(y) < 1.0,
        "rectangle" => x.abs() < aspect && y.abs() < 1.0,
        "square" => x.abs() < 1.0 && y.abs() < 1.0,
        "diamond" => x.abs() + y.abs() < 1.0,
        "oval" => (x / aspect).hypot(y) < 1.0,
        "triangle" => inside_polygon(&corners(3, 1.0), [x, y]),
        "pentagon" => inside_polygon(&corners(5, 1.0), [x, y]),
        "hexagon" => inside_polygon(&corners(6, 1.0), [x, y]),
        "star" => inside_polygon(&corners(5, 0.42), [x, y]),
        "heart" => {
            let (x, y) = (x, -y);
            (x * x + y * y - 1.0).powi(3) - x * x * y * y * y < 0.0
        }
        "cross" => (x.abs() < 0.32 && y.abs() < 1.0) || (x.abs() < 1.0 && y.abs() < 0.32),
        "arrow" => inside_polygon(&[[0.0, -1.1], [0.95, 0.05], [0.4, 0.05], [0.4, 0.9], [-0.4, 0.9], [-0.4, 0.05], [-0.95, 0.05]], [x, y]),
        // two arcs through (-1, 0), (1, 0) and (0, ±0.55)
        "eye" => {
            let r = (1.0 + 0.55f64 * 0.55) / (2.0 * 0.55);
            x.hypot(y.abs() + r - 0.55) < r
        }
        _ => panic!("{shape}"),
    }
}
/// The size at which a place comes inside.
fn gauge(shape: &str, x: f64, y: f64, aspect: f64) -> f64 {
    let (mut lo, mut hi) = (1e-6f64, 64.0f64);
    for _ in 0..26 {
        let m = 0.5 * (lo + hi);
        if inside_iris(shape, x / m, y / m, aspect) { hi = m } else { lo = m }
    }
    hi
}
/// The moment (0..1) at which a pixel of the frame changes sides. A place in pixels.
fn field(kind: &str, v: &Value, q: P2, w: f64, h: f64) -> f64 {
    let f = |k: &str, d: f64| v[k].as_f64().unwrap_or(d);
    let on = |k: &str, d: bool| v[k].as_bool().unwrap_or(d);
    let center = || match v["center"].as_array() {
        Some(c) => [c[0].as_f64().unwrap() * w, c[1].as_f64().unwrap() * h],
        None => [0.5 * w, 0.5 * h],
    };
    let a = f("angle", 0.0).to_radians();
    let (dx, dy) = (q[0] - 0.5 * w, q[1] - 0.5 * h);
    let along = dx * a.cos() + dy * a.sin();
    let across = -dx * a.sin() + dy * a.cos();
    let (len, wide) = (a.cos().abs() * w + a.sin().abs() * h, a.sin().abs() * w + a.cos().abs() * h);
    // turns clockwise from twelve
    let hand = |c: P2| ((q[0] - c[0]).atan2(-(q[1] - c[1])) / TAU).rem_euclid(1.0);
    match kind {
        "wipe" => along / len + 0.5,
        "barn_door" => {
            let x = along.abs() / (0.5 * len);
            if on("reverse", false) { 1.0 - x } else { x }
        }
        "clock_wipe" => {
            let t = hand(center()) - f("angle", 0.0) / 360.0;
            let t = if on("clockwise", true) { t } else { -t };
            (t * f("blades", 1.0)).rem_euclid(1.0)
        }
        "bands" => match v["pattern"].as_str().unwrap_or("blinds") {
            "blinds" => ((along / len + 0.5) * f("count", 8.0)).rem_euclid(1.0),
            "bands" => {
                let k = ((across / wide + 0.5) * f("count", 8.0)).floor() as i64;
                let x = along / len + 0.5;
                if k % 2 == 0 { x } else { 1.0 - x }
            }
            _ => {
                let s = len / f("count", 8.0);
                let (x, y) = (along / s, across / s);
                let (kx, ky) = (x.floor(), y.floor());
                let t = x - kx;
                if (kx + ky).rem_euclid(2.0) == 0.0 { 0.5 * t } else { 0.5 + 0.5 * t }
            }
        },
        // the two bars of an X that grow: turned by the angle
        "x_wipe" => {
            let at = |dx: f64, dy: f64| (((dx * a.cos() + dy * a.sin()) / (0.5 * w)).abs() - ((dy * a.cos() - dx * a.sin()) / (0.5 * h)).abs()).abs();
            // the last places of the frame come last
            let mut most = 0.0f64;
            for i in 0..=100 {
                let t = i as f64 / 100.0 - 0.5;
                most = most.max(at(0.5 * w, t * h)).max(at(t * w, 0.5 * h))
            }
            let x = at(dx, dy) / most;
            if on("reverse", false) { 1.0 - x } else { x }
        }
        "spiral_wipe" => {
            let c = center();
            let far = c[0].max(w - c[0]).hypot(c[1].max(h - c[1]));
            let r = (q[0] - c[0]).hypot(q[1] - c[1]);
            let t = hand(c) - f("angle", 0.0) / 360.0;
            let t = if on("clockwise", true) { t } else { -t };
            let arm = (r / far * f("turns", 4.0) - t).rem_euclid(1.0);
            // the inside a little earlier than the outside
            0.7 * arm + 0.3 * r / far
        }
        _ => panic!("{kind}"),
    }
}
fn flat(c: V4) -> Pic {
    Pic::flat(W as usize, H as usize, c)
}
const RED: V4 = [1.0, 0.0, 0.0, 1.0];
const BLUE: V4 = [0.0, 0.0, 1.0, 1.0];
/// Share of the second picture in a pixel, by what both are in this output.
fn share(c: V4) -> f64 {
    c[2] as f64 / (c[0] + c[2]).max(1e-6) as f64
}
fn part(c: V4, a: V4, b: V4) -> f64 {
    let k = if (b[2] - a[2]).abs() > (b[0] - a[0]).abs() { 2 } else { 0 };
    ((c[k] - a[k]) / (b[k] - a[k])) as f64
}
/// The kinds of the definition. Edge: a wipe. Center: a barn door opens from the middle. Radial: a clock about a point of the edge. Band and venetian:
/// the two patterns of bands.
fn wipes() -> Vec<(&'static str, Value)> {
    vec![
        ("wipe", json!({})),
        ("wipe", json!({"angle": 37})),
        ("wipe", json!({"angle": -120})),
        ("barn_door", json!({})),
        ("barn_door", json!({"angle": 65})),
        ("barn_door", json!({"reverse": true, "angle": 90})),
        ("clock_wipe", json!({})),
        ("clock_wipe", json!({"angle": 50, "clockwise": false, "center": [0.4, 0.6]})),
        ("clock_wipe", json!({"blades": 3, "angle": 20})),
        ("clock_wipe", json!({"center": [0.0, 1.0]})),
        // a middle that lies on a row of pixels
        ("clock_wipe", json!({"center": [0.6, 0.45]})),
        ("bands", json!({"pattern": "bands", "angle": 25})),
        ("bands", json!({"pattern": "bands", "count": 5})),
        ("bands", json!({"pattern": "blinds", "angle": 90, "count": 6})),
        ("bands", json!({"pattern": "blinds", "angle": 15})),
        ("bands", json!({"pattern": "checkers", "angle": 30})),
        ("x_wipe", json!({})),
        ("x_wipe", json!({"angle": 30})),
        ("x_wipe", json!({"reverse": true, "angle": -45})),
        ("spiral_wipe", json!({})),
        ("spiral_wipe", json!({"turns": 2.5, "clockwise": false, "center": [0.6, 0.45]})),
        ("spiral_wipe", json!({"angle": 120, "turns": 3.0})),
    ]
}
/// The edge of every wipe lies where the geometry has it: pixels are of one side or the other, those that an edge crosses of both, in the share that
/// is covered (as a preview and at the size of the timeline, in SDR and HDR).
#[test]
fn the_edges_of_wipes_are_where_geometry_has_them() {
    for (kind, v) in wipes() {
        for (output, size) in [("rec709", (W, H)), ("pq", (W, H)), ("rec709", (W * 2, H * 2))] {
            let pair = Pair::new(kind, v.clone(), size, output, &flat(RED), &flat(BLUE));
            let (a, b) = (pair.at(0.0, &clear(W, H)).at(9, 9), pair.at(1.0, &clear(W, H)).at(9, 9));
            for k in [0.25f32, 0.5, 0.75] {
                let img = pair.at(k, &clear(W, H));
                let share = |c: V4| part(c, a, b);
                let (w, h) = (W as f64, H as f64);
                let (mut off, mut n, mut worst) = (0.0, 0, 0.0f64);
                for y in 0..H as usize {
                    for x in 0..W as usize {
                        // 8 x 8 places of the pixel, where an edge is near
                        let at = |i: f64, j: f64| field(kind, &v, [x as f64 + i, y as f64 + j], w, h) < k as f64;
                        let mid = at(0.5, 0.5);
                        let whole = [(-0.1, -0.1), (1.1, -0.1), (-0.1, 1.1), (1.1, 1.1), (0.5, -0.1), (0.5, 1.1), (-0.1, 0.5), (1.1, 0.5)].iter().all(|q| at(q.0, q.1) == mid);
                        let want = match whole {
                            true => mid as u32 as f64,
                            false => (0..64).filter(|s| at(((s % 8) as f64 + 0.5) / 8.0, ((s / 8) as f64 + 0.5) / 8.0)).count() as f64 / 64.0,
                        };
                        let d = (share(img.at(x, y)) - want).abs();
                        off += d;
                        n += 1;
                        worst = worst.max(d);
                        // whole pixels are whole
                        if d >= 4e-3 && (want == 0.0 || want == 1.0) {
                            let mid = field(kind, &v, [x as f64 + 0.5, y as f64 + 0.5], w, h);
                            let near = (-3i64..=3).any(|i| {
                                (-3i64..=3).any(|j| {
                                    let q = [x as f64 + 0.5 + i as f64 * 0.5, y as f64 + 0.5 + j as f64 * 0.5];
                                    let f = field(kind, &v, q, w, h);
                                    // where the next band or arm begins there may be a sliver of it that is thinner than the places looked at
                                    (f < k as f64) != (want == 1.0) || (f - mid).abs() > 0.3
                                })
                            });
                            assert!(near, "{kind} {v} {output} at {k}: {x},{y} is {} and not {want}", share(img.at(x, y)));
                        }
                    }
                }
                // along an edge of a pixel's width what is covered is right to a fifth of the pixel
                let off = off / n as f64;
                assert!(off < 4e-3, "{kind} {v} {output} {} at {k}: {off:.5} in the mean, {worst:.2} at the worst", size.0);
            }
        }
    }
}
const SHAPES: [&str; 13] = ["circle", "rectangle", "diamond", "triangle", "star", "heart", "oval", "square", "pentagon", "hexagon", "cross", "arrow", "eye"];
/// An iris is its shape, at the place and the angle it is given, and grows evenly until it covers the frame.
#[test]
fn irises_are_their_shapes() {
    let (w, h) = (W as f64, H as f64);
    for shape in SHAPES {
        for (v, c, turn) in [
            (json!({"shape": shape}), [0.5, 0.5], 0.0f64),
            (json!({"shape": shape, "center": [0.4, 0.55], "rotation": 25}), [0.4, 0.55], 25.0),
            (json!({"shape": shape, "reverse": true}), [0.5, 0.5], 0.0),
        ] {
            let (si, co) = turn.to_radians().sin_cos();
            let at = |q: P2| {
                let (x, y) = ((q[0] - c[0] * w) / h, (q[1] - c[1] * h) / h);
                gauge(shape, x * co + y * si, -x * si + y * co, w / h)
            };
            // the size that covers the frame
            let mut far = 0.0f64;
            for i in 0..=2000 {
                let t = i as f64 / 2000.0;
                for q in [[t * w, 0.0], [t * w, h], [0.0, t * h], [w, t * h]] {
                    far = far.max(at(q))
                }
            }
            let pair = Pair::new("iris", v.clone(), (W, H), "rec709", &flat(RED), &flat(BLUE));
            for k in [0.25f64, 0.5, 0.75] {
                let img = pair.at(k as f32, &clear(W, H));
                let size = if v["reverse"] == true { 1.0 - k } else { k } * (far * 1.02 + 1e-3);
                let (mut off, mut wrong) = (0.0, 0);
                for y in (0..H as usize).step_by(2) {
                    for x in (0..W as usize).step_by(2) {
                        let q = |s: usize| [x as f64 + ((s % 3) as f64 + 0.5) / 3.0, y as f64 + ((s / 3) as f64 + 0.5) / 3.0];
                        let inside = (0..9).filter(|s| at(q(*s)) < size).count() as f64 / 9.0;
                        let want = if v["reverse"] == true { 1.0 - inside } else { inside };
                        let d = (share(img.at(x, y)) - want).abs();
                        off += d;
                        wrong += (d > 0.6) as u32
                    }
                }
                let n = (W * H / 4) as f64;
                assert!(off / n < 4e-3 && wrong <= 6, "{v} at {k}: {:.5} in the mean, {wrong} pixels on the wrong side", off / n);
            }
            // just before the end the frame is covered (a reversed one has closed): nothing pops
            let img = pair.at(0.99, &clear(W, H));
            let left = img.px.iter().filter(|c| share(**c) < 0.5).count();
            assert!(left <= if v["reverse"] == true { 60 } else { 0 }, "{v}: {left} pixels are left just before the end");
        }
    }
}
/// A feather is a smooth step over its share of the way, the middle of it where the hard edge would be, and all of it in the frame's time.
#[test]
fn feathers_are_smooth_steps() {
    let (w, h) = (W as f64, H as f64);
    for (kind, v, part) in [
        ("wipe", json!({"angle": 20, "softness": 40}), 0.5),
        ("barn_door", json!({"softness": 60}), 0.5),
        ("clock_wipe", json!({"softness": 60}), 0.25),
        ("x_wipe", json!({"softness": 50, "angle": 10}), 0.5),
        ("bands", json!({"pattern": "blinds", "softness": 40, "count": 3}), 0.5),
        ("spiral_wipe", json!({"softness": 30, "turns": 2.0}), 0.5),
    ] {
        let s = v["softness"].as_f64().unwrap() / 100.0 * part;
        let pair = Pair::new(kind, v.clone(), (W, H), "rec709", &flat(RED), &flat(BLUE));
        for k in [0.25f64, 0.5, 0.75] {
            let img = pair.at(k as f32, &clear(W, H));
            let edge = -0.5 * s + k * (1.0 + s);
            let (mut worst, mut seen, mut bad) = (0.0f64, 0, 0);
            for y in (3..H as usize - 3).step_by(5) {
                for x in (3..W as usize - 3).step_by(3) {
                    let at = |i: f64, j: f64| field(kind, &v, [x as f64 + 0.5 + i, y as f64 + 0.5 + j], w, h);
                    let f = at(0.0, 0.0);
                    // not where the field jumps from one hand or band to the next
                    if (0..4).any(|n| (at([2.0, -2.0, 0.0, 0.0][n], [0.0, 0.0, 2.0, -2.0][n]) - f).abs() > 0.2) {
                        continue;
                    }
                    let want = ss(0.5, -0.5, (f - edge) / s);
                    let want = if f - edge > 0.5 * s { 0.0 } else if f - edge < -0.5 * s { 1.0 } else { want };
                    let d = (share(img.at(x, y)) - want).abs();
                    worst = worst.max(d);
                    bad += (d > 0.02) as u32;
                    seen += (want > 0.02 && want < 0.98) as u32
                }
            }
            assert!(seen > 150 && bad == 0, "{kind} {v} at {k}: off by {worst:.3} ({bad} places), {seen} places in the feather");
        }
    }
}
/// A border lies along the edge and is as wide as it says, measured across it: its area over the length of the edge.
#[test]
fn borders_follow_the_edge() {
    let px = H as f64 / 1080.0;
    let green = json!([0.0, 1.0, 0.0, 1.0]);
    let area = |kind: &str, v: &Value, k: f32| {
        let img = Pair::new(kind, v.clone(), (W, H), "rec709", &flat(RED), &flat(BLUE)).at(k, &clear(W, H));
        img.px.iter().map(|c| c[1] as f64).sum::<f64>()
    };
    let (w, h) = (W as f64, H as f64);
    let width = 30.0;
    for (kind, mut v, k, length) in [
        // an upright edge, a slanted one (its chord through the middle), two doors, two bars
        ("wipe", json!({}), 0.5f32, h),
        ("wipe", json!({"angle": 90}), 0.3, w),
        ("wipe", json!({"angle": 20}), 0.5, h / 20f64.to_radians().cos()),
        ("barn_door", json!({}), 0.4, 2.0 * h),
        ("bands", json!({"pattern": "blinds", "count": 4}), 0.5, 4.0 * h),
        // one hand of the clock: where it began there is no edge any more
        ("clock_wipe", json!({}), 0.5, 0.5 * h),
        ("x_wipe", json!({}), 0.5, 4.0 * 0.5 * w.hypot(h) * 0.5 * 2.0),
    ] {
        (v["border"], v["border_color"]) = (json!(width), green.clone());
        let got = area(kind, &v, k) / length;
        assert!((got / (width * px) - 1.0).abs() < 0.06, "{kind} {v}: {got:.2} px wide, not {:.2}", width * px);
    }
    // an iris: the length of the outline of its shape
    for (shape, length) in [("circle", TAU), ("square", 8.0), ("diamond", 4.0 * 2f64.sqrt()), ("hexagon", 6.0), ("pentagon", 10.0 * (PI / 5.0).sin())] {
        let v = json!({"shape": shape, "border": width, "border_color": green});
        let mut far = 0.0f64;
        for i in 0..=200 {
            let t = i as f64 / 200.0 - 0.5;
            for q in [[t * w / h, 0.5], [t * w / h, -0.5], [0.5 * w / h, t], [-0.5 * w / h, t]] {
                far = far.max(gauge(shape, q[0], q[1], w / h))
            }
        }
        let k = 0.3;
        let got = area("iris", &v, k as f32) / (k * (far * 1.02 + 1e-3) * h * length);
        assert!((got / (width * px) - 1.0).abs() < 0.06, "{shape}: {got:.2} px wide, not {:.2}", width * px);
    }
}

// ------------------------------------------------------------------ trans-motion
/// Where a picture shows at a place, read without the renderer (cubic, over the border the last pixel).
fn read(p: &Pic, x: f64, y: f64) -> [f64; 3] {
    let (xf, yf) = (x - 0.5, y - 0.5);
    let (xi, yi) = (xf.floor(), yf.floor());
    let w = |t: f64| -> [f64; 4] {
        [
            t * (-0.5 + t * (1.0 - 0.5 * t)),
            1.0 + t * t * (-2.5 + 1.5 * t),
            t * (0.5 + t * (2.0 - 1.5 * t)),
            t * t * (-0.5 + 0.5 * t),
        ]
    };
    let (wx, wy) = (w(xf - xi), w(yf - yi));
    let mut s = [0.0; 3];
    for j in 0..4 {
        for i in 0..4 {
            let q = |v: f64, n: usize| (v.max(0.0) as usize).min(n - 1);
            let c = p.at(q(xi + i as f64 - 1.0, p.w), q(yi + j as f64 - 1.0, p.h));
            (0..3).for_each(|k| s[k] += c[k] as f64 * wx[i] * wy[j])
        }
    }
    s
}
/// What each move shows at 25, 50 and 75 %, without the blur of its movement: geometry alone.
#[test]
fn moves_are_where_geometry_has_them() {
    let (w, h) = (W as usize, H as usize);
    let (fw, fh) = (W as f64, H as f64);
    let (a, b) = (scene(Scene::Portrait, w, h), scene(Scene::Vista, w, h));
    let o = clear(W, H);
    // the pictures as they are shown
    let plain = Pair::new("cross_dissolve", json!({}), (W, H), "rec709", &a, &b);
    let (a, b) = (plain.at(0.0, &o), plain.at(1.0, &o));
    let ease = |kind: &str, e: &str, x: f64| match e {
        "linear" => x,
        "ease_in" => x * x,
        // what moves by itself sets off and arrives softly; a door opens evenly
        _ if kind == "barn_door" => x,
        _ => x * x * x * (x * (x * 6.0 - 15.0) + 10.0),
    };
    // the picture (0, 1) and the place in it that is seen; None: the edge of a sheet
    type Seen = Option<(usize, P2)>;
    let of = |kind: &str, dir: &str, q: P2, e: f64| -> Seen {
        let d = match dir {
            "left" => [-1.0, 0.0],
            "right" => [1.0, 0.0],
            "up" => [0.0, -1.0],
            _ => [0.0, 1.0],
        };
        let there = |p: P2| p[0] > 1.0 && p[0] < fw - 1.0 && p[1] > 1.0 && p[1] < fh - 1.0;
        let gone = |p: P2| p[0] < -1.0 || p[0] > fw + 1.0 || p[1] < -1.0 || p[1] > fh + 1.0;
        let pa = [q[0] - d[0] * fw * e, q[1] - d[1] * fh * e];
        let pb = [q[0] - d[0] * fw * (e - 1.0), q[1] - d[1] * fh * (e - 1.0)];
        match kind {
            // both travel together
            "push" => if there(pa) { Some((0, pa)) } else if there(pb) { Some((1, pb)) } else { None },
            // the first one leaves, the second stands
            "slide" => if there(pa) { Some((0, pa)) } else if gone(pa) { Some((1, q)) } else { None },
            "cover" => if there(pb) { Some((1, pb)) } else if gone(pb) { Some((0, q)) } else { None },
            // the halves of the first one part
            "split" => {
                let m = 0.5 * fw;
                let side = if q[0] > m { 1.0 } else { -1.0 };
                let x = q[0] - side * m * e;
                if (x - m) * side > 1.0 { Some((0, [x, q[1]])) } else if (x - m) * side < -1.0 { Some((1, q)) } else { None }
            }
            "barn_door" => {
                let x = (q[0] - 0.5 * fw).abs() / (0.5 * fw) - e;
                if x.abs() * 0.5 * fw < 1.0 { None } else { Some(if x < 0.0 { (1, q) } else { (0, q) }) }
            }
            _ => panic!("{kind}"),
        }
    };
    for (kind, dir) in [
        ("push", "left"),
        ("push", "right"),
        ("push", "up"),
        ("push", "down"),
        ("slide", "left"),
        ("slide", "down"),
        ("cover", "right"),
        ("cover", "up"),
        ("split", ""),
        ("barn_door", ""),
    ] {
        for e in ["auto", "linear", "ease_in"] {
            let mut v = json!({"ease": e});
            if !dir.is_empty() {
                v["direction"] = json!(dir)
            }
            v["motion_blur"] = json!(0);
            let pair = Pair::new(kind, v, (W, H), "rec709", &scene(Scene::Portrait, w, h), &scene(Scene::Vista, w, h));
            for k in [0.25f64, 0.5, 0.75] {
                let img = pair.at(k as f32, &o);
                let (mut sum, mut n) = (0.0, 0);
                for y in (2..h - 2).step_by(3) {
                    for x in (2..w - 2).step_by(3) {
                        let Some((p, q)) = of(kind, dir, [x as f64 + 0.5, y as f64 + 0.5], ease(kind, e, k)) else { continue };
                        let want = read(if p == 0 { &a } else { &b }, q[0], q[1]);
                        let g = img.at(x, y);
                        (0..3).for_each(|c| sum += (g[c] as f64 - want[c]).powi(2));
                        n += 3
                    }
                }
                let db = -10.0 * (sum / n as f64).log10();
                assert!(n > 20_000 && db > 45.0, "{kind} {dir} {e} at {k}: {db:.1} dB of what geometry says ({n})");
            }
        }
    }
}
/// Light between the pixels of a picture, which goes on mirrored beyond its sides.
fn light_at(p: &[[f64; 3]], (w, h): (usize, usize), x: f64, y: f64) -> [f64; 3] {
    let (x, y) = (x - 0.5, y - 0.5);
    let (bx, by) = (x.floor(), y.floor());
    let (u, v) = (x - bx, y - by);
    let map = |i: f64, n: usize| {
        let m = (i as i64).rem_euclid(2 * n as i64) as usize;
        if m < n { m } else { 2 * n - 1 - m }
    };
    let t = |i: f64, j: f64| p[map(by + j, h) * w + map(bx + i, w)];
    let (a, b, c, d) = (t(0.0, 0.0), t(1.0, 0.0), t(0.0, 1.0), t(1.0, 1.0));
    std::array::from_fn(|k| (a[k] * (1.0 - u) + b[k] * u) * (1.0 - v) + (c[k] * (1.0 - u) + d[k] * u) * v)
}
/// Sheets and doors that move while the shutter is open: the light of a frame is the mean of the pictures along their way.
#[test]
fn moving_sheets_have_the_shutter_of_their_setting() {
    let (w, h) = (W as usize, H as usize);
    let (sa, sb) = (scene(Scene::Portrait, w, h), scene(Scene::Vista, w, h));
    let frame = 1.0 / 24.0;
    for (kind, v) in [
        ("push", json!({"direction": "left"})),
        ("push", json!({"direction": "down"})),
        ("slide", json!({"direction": "right"})),
        ("cover", json!({"direction": "up"})),
        ("split", json!({})),
        ("barn_door", json!({})),
    ] {
        let pair = |blur: f64| {
            let mut v = v.clone();
            (v["motion_blur"], v["ease"]) = (json!(blur), json!("linear"));
            Pair::new(kind, v, (W, H), "rec709", &sa, &sb)
        };
        let sharp = pair(0.0);
        for (blur, p) in [(100.0, 0.5), (50.0, 0.35)] {
            let img = pair(blur).at(p as f32, &clear(W, H));
            let n = 48;
            let mut sum = vec![[0.0f64; 3]; w * h];
            for i in 0..n {
                let x = p + ((i as f64 + 0.5) / n as f64 - 0.5) * frame * blur / 100.0;
                for (s, c) in sum.iter_mut().zip(&sharp.at(x as f32, &clear(W, H)).px) {
                    (0..3).for_each(|k| s[k] += (c[k].max(0.0) as f64).powf(2.4) / n as f64)
                }
            }
            let mean = Pic { px: sum.iter().map(|s| [s[0].powf(1.0 / 2.4) as f32, s[1].powf(1.0 / 2.4) as f32, s[2].powf(1.0 / 2.4) as f32, 1.0]).collect(), ..img.clone() };
            let still = sharp.at(p as f32, &clear(W, H));
            let (db, without) = (psnr(&img, &mean), psnr(&still, &mean));
            println!("{kind} {v} {blur} % at {p}: {db:.1} dB of the mean along the way, {without:.1} without blur");
            assert!(db > 47.0 && db > without + 6.0, "{kind} {v} {blur} at {p}: {db:.1} dB, {without:.1} without it");
        }
    }
}
/// Zoom, spin and whip pan at 25, 50 and 75 %: the pictures where the move has them, changed over where it is fastest, and the mean of light along the
/// way that everything goes meanwhile.
#[test]
fn blurred_moves_are_means_along_their_way() {
    let (w, h) = (W as usize, H as usize);
    let (fw, fh) = (W as f64, H as f64);
    let o = clear(W, H);
    let (sa, sb) = (scene(Scene::Portrait, w, h), scene(Scene::Vista, w, h));
    let plain = Pair::new("cross_dissolve", json!({}), (W, H), "rec709", &sa, &sb);
    let code = |p: Pic| -> Vec<[f64; 3]> { p.px.iter().map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect() };
    let (a, b) = (code(plain.at(0.0, &o)), code(plain.at(1.0, &o)));
    let frame = 1.0 / 24.0;
    let scurve = |x: f64| x * x * x * (x * (x * 6.0 - 15.0) + 10.0);
    let mid = [0.5 * fw, 0.5 * fh];
    for (kind, v, ease) in [
        ("zoom_blur", json!({}), "auto"),
        ("zoom_blur", json!({"amount": 80}), "linear"),
        ("spin", json!({}), "auto"),
        ("spin", json!({"amount": 20}), "linear"),
        ("whip_pan", json!({}), "auto"),
        ("whip_pan", json!({"direction": "down", "amount": 80}), "linear"),
    ] {
        let mut v = v;
        v["ease"] = json!(ease);
        let pair = Pair::new(kind, v.clone(), (W, H), "rec709", &sa, &sb);
        let amount = v["amount"].as_f64().unwrap_or(50.0) / 100.0;
        let course = |x: f64| if ease == "auto" { scurve(x.clamp(0.0, 1.0)) } else { x.clamp(0.0, 1.0) };
        for p in [0.25f64, 0.5, 0.75] {
            let img = pair.at(p as f32, &o);
            let (e, bell) = (course(p), (PI * p).sin().powi(2));
            // turned and scaled about the middle
            let turned = |q: P2, scale: f64, angle: f64| {
                let (x, y) = ((q[0] - mid[0]) / scale, (q[1] - mid[1]) / scale);
                let (s, c) = angle.sin_cos();
                [mid[0] + x * c + y * s, mid[1] - x * s + y * c]
            };
            let change = ss(0.35, 0.65, e);
            let mixed: Vec<[f64; 3]> = (0..w * h)
                .map(|i| {
                    let q = [(i % w) as f64 + 0.5, (i / w) as f64 + 0.5];
                    let get = |p: &Vec<[f64; 3]>, q: P2| light_at(p, (w, h), q[0], q[1]);
                    // the light of both
                    let two = |x: [f64; 3], y: [f64; 3], t: f64| -> [f64; 3] {
                        std::array::from_fn(|k| (x[k].max(0.0).powf(2.4) * (1.0 - t) + y[k].max(0.0).powf(2.4) * t).powf(1.0 / 2.4))
                    };
                    match kind {
                        "zoom_blur" => {
                            let z = 0.25 + 1.25 * amount;
                            two(get(&a, turned(q, (z * e * 1.2).exp(), 0.0)), get(&b, turned(q, (-z * (1.0 - e) * 0.6).exp(), 0.0)), change)
                        }
                        "spin" => {
                            let turn = (0.35 + 1.3 * amount) * PI;
                            let s = 1.0 + 0.35 * bell;
                            two(get(&a, turned(q, s, turn * e)), get(&b, turned(q, s, -turn * (1.0 - e))), change)
                        }
                        _ => {
                            let swing = |x: f64| if x < 0.5 { 0.5 * (2.0 * x).powi(4) } else { 1.0 - 0.5 * (2.0 - 2.0 * x).powi(4) };
                            let down = v["direction"] == "down";
                            let (side, x) = if down { (fh, q[1]) } else { (fw, q[0]) };
                            // one picture and a half; the join is where the mirrored sides of both meet
                            let way = 1.5 * side * swing(e);
                            let (ta, tb) = (way, way - 1.5 * side);
                            let (xa, xb) = if down { (x - ta, x - tb) } else { (x + ta, x + tb) };
                            let first = if down { x > way - 0.25 * side } else { x < 1.25 * side - way };
                            let at = |x: f64| if down { [q[0], x] } else { [x, q[1]] };
                            if first { get(&a, at(xa)) } else { get(&b, at(xb)) }
                        }
                    }
                })
                .collect();
            let light: Vec<[f64; 3]> = mixed.iter().map(|c| c.map(|v| v.max(0.0).powf(2.4))).collect();
            let way = |q: P2, t: f64| -> P2 {
                let (x, y) = (q[0] - mid[0], q[1] - mid[1]);
                match kind {
                    "zoom_blur" => {
                        let k = (bell * (0.12 + 0.75 * amount) * t).exp();
                        [mid[0] + x * k, mid[1] + y * k]
                    }
                    "spin" => {
                        let (s, c) = (bell * (0.35 + 1.3 * amount) * PI * 0.30 * t).sin_cos();
                        [mid[0] + x * c - y * s, mid[1] + x * s + y * c]
                    }
                    _ => {
                        let swing = |x: f64| if x < 0.5 { 0.5 * (2.0 * x).powi(4) } else { 1.0 - 0.5 * (2.0 - 2.0 * x).powi(4) };
                        let side = if v["direction"] == "down" { fh } else { fw };
                        let span = (swing(course(p + 0.5 * frame)) - swing(course(p - 0.5 * frame))).abs() * 1.5 * side;
                        let len = (span * (0.25 + 0.75 * amount) + bell * amount * 0.22 * side).min(side * (0.15 + 0.35 * amount));
                        if v["direction"] == "down" { [q[0], q[1] + len * t] } else { [q[0] + len * t, q[1]] }
                    }
                }
            };
            let (mut sum, mut n) = (0.0, 0);
            for y in (2..h - 2).step_by(6) {
                for x in (2..w - 2).step_by(6) {
                    let q = [x as f64 + 0.5, y as f64 + 0.5];
                    let mut s = [0.0; 3];
                    let m = 400;
                    for i in 0..m {
                        let r = way(q, (i as f64 + 0.5) / m as f64 - 0.5);
                        let l = light_at(&light, (w, h), r[0], r[1]);
                        (0..3).for_each(|k| s[k] += l[k] / m as f64)
                    }
                    let g = img.at(x, y);
                    (0..3).for_each(|k| sum += (g[k] as f64 - s[k].powf(1.0 / 2.4)).powi(2));
                    n += 3
                }
            }
            let db = -10.0 * (sum / n as f64).log10();
            println!("{kind} {v} at {p}: {db:.1} dB");
            assert!(db > 38.0, "{kind} {v} at {p}: {db:.1} dB of the mean along the way");
        }
    }
}
