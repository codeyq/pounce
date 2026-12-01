//! title-style: what a style says is what is drawn. Every picture is computed here from the geometry that the style describes (an I of Helvetica Neue
//! Bold is a rectangle) and compared pixel by pixel; every case names the faults that must fail it: pictures of what a renderer with that fault would
//! make, which have to be further off than the limit.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request, TitleBounds};
use pn_render::*;
use serde_json::{Value, json};

const W: u32 = 960;
const H: u32 = 540;
/// Pixels of a point.
const K: f64 = 0.5;
/// The same picture, to a difference in shades that nobody sees (parts of one; 1/255 is 0.0039): edges are areas of 8 bits, blurs are made from reduced
/// pictures.
const SAME: f64 = 0.02;
/// Round corners of boxes: their edge is a ramp of a pixel across it, which is the area but for the bend.
const ROUND: f64 = 0.07;
/// The least that a fault changes somewhere.
const FAULT: f64 = 0.08;

fn params(v: &Value) -> ParamSet {
    let mut p = ParamSet::default();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
    }
    p
}
fn with(base: &Value, more: Value) -> Value {
    let mut b = base.clone();
    for (k, v) in more.as_object().unwrap() {
        b[k] = v.clone()
    }
    b
}
fn draw(v: &Value) -> Image {
    let p = params(v);
    let enc = Encoding::new(space("rec709"), 203.0, 100.0);
    let t = titles::render_title(&gpu().main, &Request { params: &p, t: Time::from_secs(2.0), tau: 2.0, dur: 4.0, w: W, h: H, enc }).unwrap();
    read_image(&gpu().main, &t, "rec709").unwrap()
}
fn bounds(v: &Value) -> TitleBounds {
    titles::measure_params(&params(v), Time::ZERO, W, H)
}
/// A rectangle of one letter.
fn letter() -> Value {
    json!({"text": "I", "font": "Helvetica Neue", "weight": 700, "size": 500, "max_width": 4, "color": "#f0f0f0"})
}

// ------------------------------------------------------------------ pictures from geometry
type P = [f64; 4];
#[derive(Clone)]
struct Pic(Vec<P>);
fn hex(s: &str) -> P {
    let n = |i: usize| u8::from_str_radix(&s[i..i + 2], 16).unwrap() as f64 / 255.0;
    [n(1), n(3), n(5), if s.len() > 7 { n(7) } else { 1.0 }]
}
/// Code values of a colour of the swatches.
fn code(c: P) -> P {
    let tf = space("rec709").tf;
    let e = |v: f64| tf.encode(Transfer::Srgb.decode(v));
    [e(c[0]), e(c[1]), e(c[2]), c[3]]
}
impl Pic {
    fn new() -> Pic {
        Pic(vec![[0.0; 4]; (W * H) as usize])
    }
    /// A colour over it, as much as `f` says for the middle of each pixel.
    fn over(mut self, f: impl Fn(f64, f64, usize) -> f64, c: P) -> Pic {
        for (i, p) in self.0.iter_mut().enumerate() {
            let (x, y) = ((i as u32 % W) as f64 + 0.5, (i as u32 / W) as f64 + 0.5);
            let a = f(x, y, i) * c[3];
            *p = std::array::from_fn(|k| if k < 3 { c[k] * a } else { a } + p[k] * (1.0 - a));
        }
        self
    }
    /// Colours that share the place of a letter: what each covers of a pixel is its own.
    fn parts(mut self, list: &[(Vec<f64>, P)]) -> Pic {
        for (i, p) in self.0.iter_mut().enumerate() {
            let all: f64 = list.iter().map(|(a, c)| a[i] * c[3]).sum();
            *p = std::array::from_fn(|k| list.iter().map(|(a, c)| a[i] * c[3] * if k < 3 { c[k] } else { 1.0 }).sum::<f64>() + p[k] * (1.0 - all));
        }
        self
    }
    /// The largest difference, and where.
    fn off(&self, i: &Image) -> (f64, [usize; 2]) {
        let mut worst = (0.0, [0, 0]);
        for (n, (a, b)) in self.0.iter().zip(&i.px).enumerate() {
            let d = (0..4).map(|k| (a[k] - b[k] as f64).abs()).fold(0.0, f64::max);
            if d > worst.0 {
                worst = (d, [n % W as usize, n / W as usize])
            }
        }
        worst
    }
}
/// How much of each pixel lies inside: `d` is the distance to the edge, outside positive.
fn area(d: impl Fn(f64, f64) -> f64) -> Vec<f64> {
    const N: usize = 16;
    (0..(W * H) as usize)
        .map(|i| {
            let (x, y) = ((i as u32 % W) as f64, (i as u32 / W) as f64);
            let m = d(x + 0.5, y + 0.5);
            if m.abs() > 0.75 {
                return (m < 0.0) as u32 as f64;
            }
            let hit = |k: usize| d(x + (k % N) as f64 / N as f64 + 0.5 / N as f64, y + (k / N) as f64 / N as f64 + 0.5 / N as f64) < 0.0;
            (0..N * N).filter(|k| hit(*k)).count() as f64 / (N * N) as f64
        })
        .collect()
}
/// Distance to a rectangle [x0, y0, x1, y1] with round corners, grown by `grow`.
fn rounded(r: [f64; 4], radius: f64, grow: f64) -> impl Fn(f64, f64) -> f64 {
    move |x, y| {
        let (cx, cy, hx, hy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0, (r[2] - r[0]) / 2.0 - radius, (r[3] - r[1]) / 2.0 - radius);
        let (dx, dy) = ((x - cx).abs() - hx, (y - cy).abs() - hy);
        dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - radius - grow
    }
}
fn minus(a: &[f64], b: &[f64]) -> Vec<f64> {
    a.iter().zip(b).map(|(a, b)| (a - b).max(0.0)).collect()
}
/// Abramowitz and Stegun 7.1.26.
fn erf(x: f64) -> f64 {
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    y * x.signum()
}
/// A rectangle blurred by a Gaussian.
fn soft(r: [f64; 4], sigma: f64) -> impl Fn(f64, f64) -> f64 {
    let s = sigma * std::f64::consts::SQRT_2;
    let one = move |v: f64, a: f64, b: f64| 0.5 * (erf((v - a) / s) - erf((v - b) / s));
    move |x, y| one(x, r[0], r[2]) * one(y, r[1], r[3])
}
fn four(r: Rect) -> [f64; 4] {
    [r.x, r.y, r.r(), r.b()].map(f64::from)
}
fn grown(r: [f64; 4], x: f64, y: f64) -> [f64; 4] {
    [r[0] - x, r[1] - y, r[2] + x, r[3] + y]
}
/// The right picture is the one of the geometry; with each fault it is another one.
fn check(what: &str, v: &Value, want: &Pic, same: f64, faults: &[(&str, Value)]) {
    let img = draw(v);
    let is = want.off(&img);
    println!("{what}: {:.4} at {:?}", is.0, is.1);
    let here = is.1[1] * W as usize + is.1[0];
    assert!(is.0 <= same, "{what}: {:.4} at {:?}: {:?}, not {:?}", is.0, is.1, img.px[here], want.0[here]);
    for (n, f) in faults {
        let d = want.off(&draw(&with(v, f.clone())));
        println!("    {n}: {:.4}", d.0);
        assert!(d.0 >= FAULT.max(2.0 * same), "{what}, {n}: a difference of {:.4} would not be seen", d.0);
    }
}
fn ink() -> [f64; 4] {
    four(bounds(&letter()).ink)
}
fn glyph() -> Vec<f64> {
    area(rounded(ink(), 0.0, 0.0))
}

/// Multiple strokes: rings around the letter, each as wide as it says, outside of the one before, in its colour; with round corners.
#[test]
fn strokes_are_rings() {
    let (f, w) = (code(hex("#f0f0f0")), |pt: f64| pt * K);
    let at = |reach: f64| area(rounded(ink(), 0.0, reach));
    let v = with(&letter(), json!({"stroke_width": 12, "stroke_color": "#d4145a", "stroke2_width": 20, "stroke2_color": "#1b2a52", "stroke3_width": 8, "stroke3_color": "#ffcc00"}));
    let (a, b, c, d) = (glyph(), at(w(12.0)), at(w(32.0)), at(w(40.0)));
    let want = Pic::new().parts(&[
        (a.clone(), f),
        (minus(&b, &a), code(hex("#d4145a"))),
        (minus(&c, &b), code(hex("#1b2a52"))),
        (minus(&d, &c), code(hex("#ffcc00"))),
    ]);
    check(
        "three strokes",
        &v,
        &want,
        SAME,
        &[
            ("the third is missing", json!({"stroke3_width": 0})),
            ("the second is missing", json!({"stroke2_width": 0})),
            ("only one", json!({"stroke2_width": 0, "stroke3_width": 0})),
            ("none", json!({"stroke_width": 0, "stroke2_width": 0, "stroke3_width": 0})),
            ("colours exchanged", json!({"stroke_color": "#1b2a52", "stroke2_color": "#d4145a"})),
            ("half as wide", json!({"stroke_width": 6, "stroke2_width": 10, "stroke3_width": 4})),
            ("half a pixel wider", json!({"stroke_width": 13})),
            ("one colour for all", json!({"stroke2_color": "#d4145a", "stroke3_color": "#d4145a"})),
        ],
    );
    // a stroke that lets see through
    let v = with(&letter(), json!({"stroke_width": 24, "stroke_color": "#d4145a80"}));
    let want = Pic::new().parts(&[(a.clone(), f), (minus(&at(12.0), &a), code(hex("#d4145a80")))]);
    check("half a stroke", &v, &want, SAME, &[("opaque", json!({"stroke_color": "#d4145a"})), ("none", json!({"stroke_width": 0}))]);
}
/// Soft shadow: the letter blurred by a Gaussian of half the blur, at its offset, in its colour, under the letter; its strength lays it over itself.
#[test]
fn shadows_are_soft() {
    let f = code(hex("#f0f0f0"));
    for (blur, off, strength) in [(40.0, [30.0, 24.0], 100.0), (80.0, [-20.0, 40.0], 300.0), (16.0, [0.0, -30.0], 100.0)] {
        let r = ink();
        let r = [r[0] + off[0] * K, r[1] + off[1] * K, r[2] + off[0] * K, r[3] + off[1] * K];
        let g = soft(r, blur * K / 2.0);
        let want = Pic::new().over(|x, y, _| 1.0 - (1.0 - g(x, y)).powf(strength / 100.0), code(hex("#204080c0"))).parts(&[(glyph(), f)]);
        let v = with(&letter(), json!({"shadow": true, "shadow_offset": off, "shadow_blur": blur, "shadow_color": "#204080c0", "shadow_strength": strength}));
        let mut faults = vec![
            ("none", json!({"shadow": false})),
            ("hard", json!({"shadow_blur": 0})),
            ("twice as soft", json!({"shadow_blur": blur * 2.0})),
            ("the other way", json!({"shadow_offset": [-off[0], -off[1]]})),
            ("straight below", json!({"shadow_offset": [0, 0]})),
            ("another colour", json!({"shadow_color": "#000000c0"})),
            ("opaque", json!({"shadow_color": "#204080"})),
            ("stronger", json!({"shadow_strength": strength * 2.0})),
        ];
        if strength != 100.0 {
            faults.push(("not stronger", json!({"shadow_strength": 100})))
        }
        check(&format!("shadow {blur} {off:?} {strength}"), &v, &want, SAME, &faults);
    }
}
/// Background box: around the text with its padding and its round corners, in its colour, under the letters; its outline inside of its edge; around
/// each line for itself when it says so.
#[test]
fn boxes_have_padding_and_corners() {
    let f = code(hex("#f0f0f0"));
    let v = with(&letter(), json!({"box": true, "box_color": "#14326ee0", "box_pad": [60, 24], "box_radius": 40}));
    let r = grown(four(bounds(&letter()).text), 60.0 * K, 24.0 * K);
    let bx = area(rounded(r, 40.0 * K, 0.0));
    let want = Pic::new().over(|_, _, i| bx[i], code(hex("#14326ee0"))).parts(&[(glyph(), f)]);
    let faults = [
        ("none", json!({"box": false})),
        ("no padding", json!({"box_pad": [0, 0]})),
        ("padding exchanged", json!({"box_pad": [24, 60]})),
        ("a point more", json!({"box_pad": [61, 24]})),
        ("no corners", json!({"box_radius": 0})),
        ("corners half as round", json!({"box_radius": 20})),
        ("opaque", json!({"box_color": "#14326e"})),
        ("another colour", json!({"box_color": "#000000e0"})),
    ];
    check("box", &v, &want, ROUND, &faults);
    let inner = area(rounded(grown(r, -6.0, -6.0), 40.0 * K - 6.0, 0.0));
    let ring = minus(&bx, &inner);
    let want = Pic::new().over(|_, _, i| bx[i], code(hex("#14326ee0"))).over(|_, _, i| ring[i], code(hex("#ffcc00"))).parts(&[(glyph(), f)]);
    let o = with(&v, json!({"box_stroke": 12, "box_stroke_color": "#ffcc00"}));
    check("box with an outline", &o, &want, ROUND, &[("none", json!({"box_stroke": 0})), ("thinner", json!({"box_stroke": 10})), ("another colour", json!({"box_stroke_color": "#ffffff"}))]);
    // two lines of different lengths: the box around both, or one around each
    let two = json!({"text": "III\nI", "font": "Helvetica Neue", "weight": 700, "size": 200, "line_spacing": 1.8, "max_width": 4, "color": "#f0f0f000", "box": true,
        "box_color": "#14326e", "box_pad": [20, 10], "box_radius": 12});
    let each = with(&two, json!({"box_scope": 1}));
    let b = bounds(&each);
    assert_eq!(b.lines.len(), 2);
    let fields: Vec<Vec<f64>> = b.lines.iter().map(|l| area(rounded(grown(four(l.rect), 10.0, 5.0), 6.0, 0.0))).collect();
    let want = Pic::new().over(|_, _, i| fields[0][i].max(fields[1][i]), code(hex("#14326e")));
    check("a box for each line", &each, &want, ROUND, &[("one around both", json!({"box_scope": 0})), ("no padding", json!({"box_pad": [0, 0]}))]);
    // a line is so many times its size high, so that the boxes say something of where the lines are
    for l in &b.lines {
        assert!((l.rect.h as f64 - 1.2 * 200.0 * K).abs() < 0.01, "{:?}", l.rect);
    }
}
/// OKLab as it is published, for the colours between.
fn between(a: P, b: P, t: f64) -> P {
    let lab = |c: P| {
        let l = [c[0], c[1], c[2]].map(|v| Transfer::Srgb.decode(v));
        let m = [[0.4122214708, 0.5363325363, 0.0514459929], [0.2119034982, 0.6806995451, 0.1073969566], [0.0883024619, 0.2817188376, 0.6299787005]]
            .map(|r| (r[0] * l[0] + r[1] * l[1] + r[2] * l[2]).cbrt());
        [[0.2104542553, 0.7936177850, -0.0040720468], [1.9779984951, -2.4285922050, 0.4505937099], [0.0259040371, 0.7827717662, -0.8086757660]]
            .map(|r| r[0] * m[0] + r[1] * m[1] + r[2] * m[2])
    };
    let t = t.clamp(0.0, 1.0);
    let (x, y) = (lab(a), lab(b));
    let o: [f64; 3] = std::array::from_fn(|i| x[i] + (y[i] - x[i]) * t);
    let m = [[0.3963377774, 0.2158037573], [-0.1055613458, -0.0638541728], [-0.0894841775, -1.2914855480]].map(|r| (o[0] + r[0] * o[1] + r[1] * o[2]).powi(3));
    let c = [[4.0767416621, -3.3077115913, 0.2309699292], [-1.2684380046, 2.6097574011, -0.3413193965], [-0.0041960863, -0.7034186147, 1.7076147010]]
        .map(|r| Transfer::Srgb.encode((r[0] * m[0] + r[1] * m[1] + r[2] * m[2]).clamp(0.0, 1.0)));
    [c[0], c[1], c[2], a[3] + (b[3] - a[3]) * t]
}
/// Gradient fill: from one colour to the other over the title, the line or the letter, in its direction, between its ends; through its stops; from the
/// middle; on the stroke.
#[test]
fn gradients_run_where_they_say() {
    let (a, b) = (hex("#ff4d1a"), hex("#1a66ff"));
    // three letters, so that the title, its lines and a letter are different places
    let base = json!({"text": "II\nI", "font": "Helvetica Neue", "weight": 700, "size": 200, "line_spacing": 1.3, "max_width": 4, "color": "#ff4d1a", "color2": "#1a66ff", "fill": 1});
    let m = bounds(&base);
    // the letters of a line: from its first to its last, 0.88 of the size high around its middle
    let line = |n: usize| {
        let r = four(m.lines[n].rect);
        let y = (r[1] + r[3]) / 2.0;
        [r[0], y - 0.44 * 200.0 * K, r[2], y + 0.44 * 200.0 * K]
    };
    let whole = {
        let (p, q) = (line(0), line(1));
        [p[0].min(q[0]), p[1].min(q[1]), p[2].max(q[2]), p[3].max(q[3])]
    };
    let flat = draw(&with(&base, json!({"fill": 0, "color": "#ffffff"})));
    // well inside of the letters
    let inside: Vec<usize> = (0..flat.px.len())
        .filter(|i| {
            let (x, y) = (i % W as usize, i / W as usize);
            x > 1 && y > 1 && x + 2 < W as usize && y + 2 < H as usize && (0..25).all(|k| flat.px[(y + k / 5 - 2) * W as usize + x + k % 5 - 2][3] == 1.0)
        })
        .collect();
    assert!(inside.len() > 2000);
    let off = |v: &Value, colour: &dyn Fn(f64, f64) -> P| -> f64 {
        let i = draw(v);
        inside.iter().fold(0.0, |w: f64, n| {
            let c = code(colour((n % W as usize) as f64 + 0.5, (n / W as usize) as f64 + 0.5));
            (0..4).fold(w, |w, k| w.max((i.px[*n][k] as f64 - if k < 3 { c[k] * c[3] } else { c[3] }).abs()))
        })
    };
    // a place as a share of the way over a rectangle: corners lie at its ends whatever the angle
    let along = |r: [f64; 4], angle: f64| {
        move |x: f64, y: f64| {
            let (u, v) = ((x - r[0]) / (r[2] - r[0]) - 0.5, (y - r[1]) / (r[3] - r[1]) - 0.5);
            let (s, c) = angle.to_radians().sin_cos();
            (u * c + v * s) / (c.abs() + s.abs()) + 0.5
        }
    };
    let line_of = |y: f64| if y < (line(0)[3] + line(1)[1]) / 2.0 { 0 } else { 1 };
    let letter_of = |x: f64, y: f64| -> [f64; 4] {
        let n = line_of(y);
        let c: Vec<f64> = m.lines[n].carets.iter().map(|c| c.1 as f64).collect();
        let i = c.windows(2).position(|w| x >= w[0] && x < w[1]).unwrap_or(0);
        [c[i], line(n)[1], c[i + 1], line(n)[3]]
    };
    let one = |what: &str, more: Value, colour: &dyn Fn(f64, f64) -> P, faults: &[(&str, Value)]| {
        let v = with(&base, more);
        let d = off(&v, colour);
        println!("{what}: {d:.4}");
        assert!(d <= SAME, "{what}: {d:.4}");
        for (n, f) in faults.iter().chain(&[("one colour", json!({"fill": 0}))]) {
            let d = off(&with(&v, f.clone()), colour);
            println!("    {n}: {d:.4}");
            assert!(d >= FAULT, "{what}, {n}: {d:.4}");
        }
    };
    let turned: [(&str, Value); 3] = [("the other way", json!({"fill_angle": -90})), ("across", json!({"fill_angle": 0})), ("from the middle", json!({"fill": 2}))];
    one("downwards", json!({"fill_angle": 90}), &|x, y| between(a, b, along(whole, 90.0)(x, y)), &turned);
    one("to the right", json!({"fill_angle": 0}), &|x, y| between(a, b, along(whole, 0.0)(x, y)), &[("downwards", json!({"fill_angle": 90})), ("the other way", json!({"fill_angle": 180}))]);
    one("at an angle", json!({"fill_angle": 30}), &|x, y| between(a, b, along(whole, 30.0)(x, y)), &[("another angle", json!({"fill_angle": 60})), ("the other way", json!({"fill_angle": 210}))]);
    one(
        "over a part",
        json!({"fill_angle": 90, "fill_range": [0.3, 0.6]}),
        &|x, y| between(a, b, (along(whole, 90.0)(x, y) - 0.3) / 0.3),
        &[("over all of it", json!({"fill_range": [0, 1]}))],
    );
    one(
        "by line",
        json!({"fill_angle": 90, "fill_scope": 1}),
        &|x, y| between(a, b, along(line(line_of(y)), 90.0)(x, y)),
        &[("over the title", json!({"fill_scope": 0}))],
    );
    one(
        "by letter",
        json!({"fill_angle": 0, "fill_scope": 3}),
        &|x, y| between(a, b, along(letter_of(x, y), 0.0)(x, y)),
        &[("over the title", json!({"fill_scope": 0})), ("by line", json!({"fill_scope": 1}))],
    );
    one(
        "from the middle",
        json!({"fill": 2}),
        &|x, y| {
            let (u, v) = ((x - whole[0]) / (whole[2] - whole[0]) - 0.5, (y - whole[1]) / (whole[3] - whole[1]) - 0.5);
            between(a, b, u.hypot(v) * std::f64::consts::SQRT_2)
        },
        &[("in a line", json!({"fill": 1}))],
    );
    let stops = [(0.0, hex("#fff6d0")), (0.25, hex("#c8782e")), (0.5, hex("#4a8ac0")), (1.0, hex("#33265a"))];
    one(
        "through stops",
        json!({"fill_angle": 90, "fill_stops": "#fff6d0 0, #c8782e 0.25, #4a8ac0 0.5, #33265a 1"}),
        &|x, y| {
            let t = along(whole, 90.0)(x, y).clamp(0.0, 1.0);
            let i = stops.windows(2).position(|w| t <= w[1].0).unwrap_or(2);
            between(stops[i].1, stops[i + 1].1, (t - stops[i].0) / (stops[i + 1].0 - stops[i].0))
        },
        &[("without them", json!({"fill_stops": ""})), ("two of them", json!({"fill_stops": "#fff6d0 0, #33265a 1"}))],
    );
    // the stroke has its own
    let v = with(&letter(), json!({"stroke_width": 40, "stroke_color": "#ff4d1a", "stroke_color_b": "#1a66ff", "stroke_fill": 1, "fill_angle": 90}));
    let r = {
        let (r, i) = (four(bounds(&letter()).lines[0].rect), ink());
        let y = (r[1] + r[3]) / 2.0;
        ([r[0], y - 0.44 * 500.0 * K, r[2], y + 0.44 * 500.0 * K], i)
    };
    let ring = |img: &Image| {
        let d = rounded(r.1, 0.0, 0.0);
        let mut worst = 0.0f64;
        for (i, p) in img.px.iter().enumerate() {
            let (x, y) = ((i as u32 % W) as f64 + 0.5, (i as u32 / W) as f64 + 0.5);
            if d(x, y) > 1.5 && d(x, y) < 18.0 {
                let c = code(between(a, b, along(r.0, 90.0)(x, y)));
                worst = (0..3).fold(worst, |w, k| w.max((p[k] as f64 - c[k]).abs()))
            }
        }
        worst
    };
    let is = ring(&draw(&v));
    println!("stroke: {is:.4}");
    assert!(is <= SAME, "{is:.4}");
    for f in [json!({"stroke_fill": 0}), json!({"fill_angle": -90}), json!({"stroke_color_b": "#ffffff"})] {
        assert!(ring(&draw(&with(&v, f.clone()))) >= FAULT, "{f}");
    }
}
/// All caps: the picture of the text in capitals, with the letters that become two; what has none stays.
#[test]
fn capitals_are_those_of_the_text() {
    let base = |text: &str| json!({"text": text, "font": "Helvetica Neue", "weight": 500, "size": 70, "max_width": 4, "tracking": 40});
    for (text, caps) in [("Straße im März", "STRASSE IM MÄRZ"), ("episode 01: été", "EPISODE 01: ÉTÉ"), ("光 light 光", "光 LIGHT 光"), ("ŽLUTÝ kůň", "ŽLUTÝ KŮŇ")] {
        let (is, want, plain) = (draw(&with(&base(text), json!({"uppercase": true}))), draw(&base(caps)), draw(&base(text)));
        let apart = |a: &Image, b: &Image| a.px.iter().zip(&b.px).filter(|(a, b)| (a[3] - b[3]).abs() > 0.5).count();
        assert_eq!(apart(&is, &want), 0, "{text}");
        assert!(apart(&plain, &want) > 300, "{text}: a fault would not be seen");
    }
}
/// Inner shadow: inside of the letter, from the side it is moved away from, soft.
#[test]
fn inner_shadows_lie_inside() {
    let (f, c) = (code(hex("#f0f0f0")), code(hex("#203060")));
    let v = with(&letter(), json!({"inner": true, "inner_offset": [10, 16], "inner_blur": 20, "inner_color": "#203060c0"}));
    let r = ink();
    let g = soft([r[0] + 5.0, r[1] + 8.0, r[2] + 5.0, r[3] + 8.0], 5.0);
    let shape = glyph();
    let mut want = Pic::new();
    for (i, p) in want.0.iter_mut().enumerate() {
        let (x, y) = ((i as u32 % W) as f64 + 0.5, (i as u32 / W) as f64 + 0.5);
        let k = hex("#203060c0")[3] * (1.0 - g(x, y)).clamp(0.0, 1.0);
        *p = std::array::from_fn(|n| if n < 3 { (f[n] + (c[n] - f[n]) * k) * shape[i] } else { shape[i] })
    }
    let faults = [
        ("none", json!({"inner": false})),
        ("from the other side", json!({"inner_offset": [-10, -16]})),
        ("from everywhere", json!({"inner_offset": [0, 0]})),
        ("hard", json!({"inner_blur": 0})),
        ("twice as soft", json!({"inner_blur": 40})),
        ("another colour", json!({"inner_color": "#ff3060c0"})),
        ("opaque", json!({"inner_color": "#203060"})),
    ];
    check("inner shadow", &v, &want, SAME, &faults);
}
/// How much there is of a colour at a distance to the right of the letter, at its middle.
fn beside(i: &Image, d: f64) -> [f64; 4] {
    let r = ink();
    let (x, y) = ((r[2] + d) as u32, ((r[1] + r[3]) / 2.0) as u32);
    i.px[(y * W + x) as usize].map(f64::from)
}
/// Glow: light of its colour around the letter, less and less with the distance, gone at twice its radius; more of it with more strength. Bevel: the
/// edges towards the light are lighter, those away from it darker, the face stays. The line beside it, the lines under it.
#[test]
fn glow_bevel_and_line_are_where_they_say() {
    let v = with(&letter(), json!({"glow": true, "glow_color": "#27b8ff", "glow_radius": 60, "glow_strength": 100}));
    let c = code(hex("#27b8ff"));
    // where it is said to be: (is it right)
    let right = |i: &Image| -> std::result::Result<(), String> {
        let v: Vec<[f64; 4]> = [2.0, 8.0, 15.0, 30.0, 45.0].iter().map(|d| beside(i, *d)).collect();
        let a: Vec<f64> = v.iter().map(|p| p[3]).collect();
        let err = |s: &str| Err(format!("{s}: {a:?}"));
        if !a.windows(2).all(|w| w[1] < w[0]) {
            return err("less with the distance");
        }
        if !(0.45..0.95).contains(&a[0]) || a[2] < 0.15 || a[4] > 0.12 || beside(i, 70.0)[3] > 0.004 {
            return err("as far as its radius says");
        }
        if v[..4].iter().any(|p| (0..3).any(|k| (p[k] / p[3] - c[k]).abs() > 0.02)) {
            return err("its colour");
        }
        let face = beside(i, -10.0);
        if (0..3).any(|k| (face[k] - code(hex("#f0f0f0"))[k]).abs() > 0.005) {
            return err("the letter itself");
        }
        Ok(())
    };
    right(&draw(&v)).unwrap();
    for f in [
        json!({"glow": false}),
        json!({"glow_color": "#ff3030"}),
        json!({"glow_radius": 20}),
        json!({"glow_radius": 150}),
        json!({"glow_strength": 25}),
        json!({"glow": false, "shadow": true, "shadow_offset": [0, 0], "shadow_blur": 0, "shadow_color": "#27b8ff"}),
    ] {
        assert!(right(&draw(&with(&v, f.clone()))).is_err(), "{f}");
    }
    let v = with(&letter(), json!({"color": "#808080", "bevel": true, "bevel_size": 16, "bevel_angle": -120, "bevel_strength": 80}));
    // from above and a little from the left: (top, left, bottom, right edge against the face)
    let lit = |i: &Image| -> [f64; 4] {
        let r = ink();
        let at = |x: f64, y: f64| i.px[(y as u32 * W + x as u32) as usize][1] as f64;
        let (cx, cy) = ((r[0] + r[2]) / 2.0, (r[1] + r[3]) / 2.0);
        let face = at(cx, cy);
        assert!((face - code(hex("#808080"))[1]).abs() < 0.02, "the face: {face}");
        [at(cx, r[1] + 2.0) - face, at(r[0] + 2.0, cy) - face, at(cx, r[3] - 3.0) - face, at(r[2] - 3.0, cy) - face]
    };
    let ok = |e: [f64; 4]| e[0] > 0.1 && e[1] > 0.03 && e[2] < -0.1 && e[3] < -0.03 && e[0] > e[1] && e[2] < e[3];
    let is = lit(&draw(&v));
    println!("bevel {is:?}");
    assert!(ok(is), "{is:?}");
    for f in [json!({"bevel": false}), json!({"bevel_angle": 60}), json!({"bevel_angle": 150}), json!({"bevel_strength": 0})] {
        assert!(!ok(lit(&draw(&with(&v, f.clone())))), "{f}");
    }
    assert!(lit(&draw(&with(&v, json!({"bevel_strength": 40}))))[0] < is[0] * 0.75, "half as strong");
    // the line: at the left of text that stands at the left, from its capitals to its foot, so wide, in its colour
    let v = json!({"text": "III\nII", "font": "Helvetica Neue", "weight": 700, "size": 200, "align": 0, "position": [0.3, 0.5], "max_width": 4, "color": "#f0f0f0",
        "line": true, "line_color": "#ffcc00", "line_width": 24, "second_weight": 300, "second_size": 50, "second_opacity": 60});
    let img = draw(&v);
    let b = bounds(&v);
    let a = four(b.accent.unwrap());
    assert!((a[2] - a[0] - 12.0).abs() < 0.01 && a[2] < b.text.x as f64 && b.text.x as f64 - a[2] < 100.0 * K, "{a:?} {:?}", b.text);
    let count = |i: &Image, near: &str| {
        let c = code(hex(near));
        i.px.iter().filter(|p| (0..3).all(|k| (p[k] as f64 - c[k]).abs() < 0.01) && p[3] > 0.99).count() as f64
    };
    let full = (a[2] - a[0]) * (a[3] - a[1]);
    let of = |i: &Image| count(i, "#ffcc00") / full;
    println!("line {:.3}", of(&img));
    assert!((0.85..=1.0).contains(&of(&img)), "{}", of(&img));
    for f in [json!({"line": false}), json!({"line_color": "#ffffff"}), json!({"line_width": 12}), json!({"line_width": 48})] {
        assert!(!(0.85..=1.0).contains(&of(&draw(&with(&v, f.clone())))), "{f}");
    }
    // the second line: (height against the first, opacity, width of its stems against its height)
    let look = |i: &Image| -> [f64; 3] {
        let rows: Vec<(u32, f32)> = (0..H).map(|y| (y, (b.text.x as u32..W).map(|x| i.px[(y * W + x) as usize][3]).fold(0.0, f32::max))).collect();
        let mut v: Vec<(u32, u32, f32)> = vec![];
        for (y, a) in rows.into_iter().filter(|r| r.1 > 0.3) {
            match v.last_mut() {
                Some(l) if l.1 + 1 == y => (l.1, l.2) = (y, l.2.max(a)),
                _ => v.push((y, y, a)),
            }
        }
        assert_eq!(v.len(), 2, "{v:?}");
        let high = |n: usize| (v[n].1 - v[n].0 + 1) as f64;
        let y = (v[1].0 + v[1].1) / 2;
        let stem = (b.text.x as u32..W).map(|x| i.px[(y * W + x) as usize][3] as f64).sum::<f64>() / v[1].2 as f64 / 2.0;
        [high(1) / high(0), v[1].2 as f64, stem / high(1)]
    };
    let is = look(&img);
    println!("second line {is:?}");
    assert!((is[0] - 0.5).abs() < 0.02 && (is[1] - 0.6).abs() < 0.01 && is[2] < 0.16, "{is:?}");
    let other = |f: Value| look(&draw(&with(&v, f)));
    assert!((other(json!({"second_size": 80}))[0] - 0.8).abs() < 0.02, "its size");
    assert!((other(json!({"second_opacity": 90}))[1] - 0.9).abs() < 0.01, "its opacity");
    assert!(other(json!({"second_weight": 800}))[2] > is[2] * 1.6, "its weight");
}
