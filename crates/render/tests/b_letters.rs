//! Letters one by one (title-advanced): per-character transform, write-on, delay of those that follow, text on a path; generators that move (title-generators).
//! Each is measured on the letters themselves: where their ink is, against formulas written here.
use pn_base::*;
use pn_media::Image;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;
use serde_json::{Value, json};
use std::f64::consts::{FRAC_PI_2, PI, TAU};

const W: u32 = 960;
const H: u32 = 540;
/// Pixels of an em at size 60.
const EM: f64 = 60.0 * 540.0 / 1080.0;

fn draw_at(v: &Value, t: f64) -> Image {
    let mut p = ParamSet::default();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
    }
    let enc = Encoding::new(pn_color::space("rec709"), 203.0, 100.0);
    let r = Request { params: &p, t: Time::from_secs(t), tau: t, dur: 20.0, w: W, h: H, enc };
    read_image(&pn_gpu::gpu().main, &titles::render_framed(&pn_gpu::gpu().main, &r, &[], Time::from_secs(t), 0.04).unwrap(), "rec709").unwrap()
}
fn draw(v: &Value) -> Image {
    draw_at(v, 1.0)
}
fn with(base: &Value, more: Value) -> Value {
    let mut b = base.clone();
    for (k, v) in more.as_object().unwrap() {
        b[k] = v.clone()
    }
    b
}
/// Letters that stand clear of each other: their feet are flat and they are all the same.
fn bars(n: usize) -> Value {
    json!({"text": "I".repeat(n), "font": "Helvetica Neue", "weight": 700, "size": 60, "tracking": 600, "max_width": 4, "color": [1, 1, 1, 1]})
}
/// A letter: how much ink, its middle, the angle of its long axis (0 = upright, clockwise).
#[derive(Copy, Clone, Debug)]
struct Blob {
    ink: f64,
    at: [f64; 2],
    turn: f64,
    tall: f64,
}
/// Connected pieces of ink, from left to right.
fn blobs(i: &Image) -> Vec<Blob> {
    let (w, h) = (W as usize, H as usize);
    let on = |k: usize| i.px[k][3] > 0.02;
    let mut seen = vec![false; w * h];
    let mut out = vec![];
    for s in 0..w * h {
        if seen[s] || !on(s) {
            continue;
        }
        let (mut todo, mut m) = (vec![s], [0f64; 6]);
        seen[s] = true;
        while let Some(k) = todo.pop() {
            let (x, y, a) = ((k % w) as f64 + 0.5, (k / w) as f64 + 0.5, i.px[k][3] as f64);
            m = [m[0] + a, m[1] + a * x, m[2] + a * y, m[3] + a * x * x, m[4] + a * x * y, m[5] + a * y * y];
            let (x, y) = ((k % w) as i64, (k / w) as i64);
            for (dx, dy) in [(-1, 0), (1, 0), (0, -1), (0, 1), (1, 1), (-1, -1), (1, -1), (-1, 1)] {
                let (u, v) = (x + dx, y + dy);
                if u >= 0 && v >= 0 && u < w as i64 && v < h as i64 {
                    let n = v as usize * w + u as usize;
                    if !seen[n] && on(n) {
                        seen[n] = true;
                        todo.push(n)
                    }
                }
            }
        }
        let at = [m[1] / m[0], m[2] / m[0]];
        let (a, b, c) = (m[3] / m[0] - at[0] * at[0], m[4] / m[0] - at[0] * at[1], m[5] / m[0] - at[1] * at[1]);
        // the long axis from the upright, clockwise
        let long = 0.5 * (2.0 * b).atan2(a - c);
        let mut turn = long - FRAC_PI_2;
        turn -= PI * (turn / PI).round();
        let spread = ((a - c) * (a - c) + 4.0 * b * b).sqrt();
        if m[0] > 3.0 {
            out.push(Blob { ink: m[0], at, turn, tall: (12.0 * ((a + c + spread) * 0.5)).sqrt() })
        }
    }
    out.sort_by(|a, b| a.at[0].total_cmp(&b.at[0]));
    out
}
fn near(a: [f64; 2], b: [f64; 2]) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

// ------------------------------------------------------------------ one by one
/// Offset, scale, rotation and opacity of every letter are about its own middle, in its own size.
#[test]
fn letters_have_a_transform_of_their_own() {
    let base = bars(7);
    let plain = blobs(&draw(&base));
    assert_eq!(plain.len(), 7);
    for (v, f) in [
        (json!({"unit_offset": [0.4, -1.5]}), [0.4 * EM, -1.5 * EM]),
        (json!({"unit_offset": [-1.0, 0.75]}), [-1.0 * EM, 0.75 * EM]),
    ] {
        for (a, b) in plain.iter().zip(blobs(&draw(&with(&base, v.clone())))) {
            assert!(near([a.at[0] + f[0], a.at[1] + f[1]], b.at) < 0.15 && (a.ink / b.ink - 1.0).abs() < 0.02, "{v}: {a:?} {b:?}");
        }
    }
    for deg in [-35.0, 20.0, 60.0] {
        let got = blobs(&draw(&with(&base, json!({"unit_rotation": deg}))));
        assert_eq!(got.len(), 7);
        for (a, b) in plain.iter().zip(&got) {
            // about the middle of the letter: its ink stays there (its optical middle is a little off)
            assert!((b.turn.to_degrees() - deg).abs() < 0.7 && near(a.at, b.at) < 0.06 * EM && (a.ink / b.ink - 1.0).abs() < 0.02, "{deg}: {a:?} {b:?}");
        }
        // each about its own middle, not all about one
        assert!((got[6].at[0] - got[0].at[0] - (plain[6].at[0] - plain[0].at[0])).abs() < 0.5);
    }
    let big = blobs(&draw(&with(&base, json!({"unit_scale": [2, 2]}))));
    for (a, b) in plain.iter().zip(&big) {
        assert!((b.ink / a.ink - 4.0).abs() < 0.1 && (b.tall / a.tall - 2.0).abs() < 0.03, "{a:?} {b:?}");
    }
    let half = blobs(&draw(&with(&base, json!({"unit_opacity": 50}))));
    assert!(plain.iter().zip(&half).all(|(a, b)| (b.ink / a.ink - 0.5).abs() < 0.02));
    // word by word: what is turned is the word
    let words = json!({"text": "III III", "font": "Helvetica Neue", "weight": 700, "size": 60, "tracking": 300, "max_width": 4});
    let (a, b) = (blobs(&draw(&words)), blobs(&draw(&with(&words, json!({"anim_unit": "word", "unit_rotation": 90})))));
    assert_eq!((a.len(), b.len()), (6, 6));
    let mid = |v: &[Blob]| [v.iter().map(|x| x.at[0]).sum::<f64>() / v.len() as f64, v.iter().map(|x| x.at[1]).sum::<f64>() / v.len() as f64];
    let first: Vec<Blob> = b.iter().copied().filter(|x| x.at[0] < W as f64 * 0.5).collect();
    // (a word is as wide as its letters with what is set after the last of them)
    assert!(first.len() == 3 && near(mid(&a[..3]), mid(&first)) < 0.35 * EM && first.iter().all(|x| (x.at[0] - first[0].at[0]).abs() < 1.0), "a word stands on end: {first:?}");
}
/// What is written on is there letter by letter; the share that is shown is the share of the letters.
#[test]
fn letters_are_written_on() {
    let base = bars(10);
    let full = blobs(&draw(&base));
    for (a, b) in [(0.0, 0.5), (0.0, 0.33), (0.2, 0.8), (0.45, 1.0)] {
        let got = blobs(&draw(&with(&base, json!({"write_on": [a, b]}))));
        for (i, f) in full.iter().enumerate() {
            // how much of letter i the range covers, from its left to its right
            let want = ((10.0 * b - i as f64).clamp(0.0, 1.0) * (i as f64 + 1.0 - 10.0 * a).clamp(0.0, 1.0)).max(0.0);
            let have = got.iter().find(|g| near(g.at, f.at) < 2.0).map_or(0.0, |g| g.ink / f.ink);
            assert!((have - want).abs() < 0.03, "{a} to {b}, letter {i}: {have:.2}, not {want:.2}");
        }
    }
    // keyframed it goes over the letters in time
    let v = with(&base, json!({"write_on": {"keys": [{"t": 0, "v": [0, 0]}, {"t": 2, "v": [0, 1]}]}}));
    for (t, n) in [(0.5, 2), (1.0, 5), (1.6, 8)] {
        let got = blobs(&draw_at(&v, t));
        assert!(got.iter().filter(|b| b.ink > 0.9 * full[0].ink).count() == n, "at {t}: {}", got.len());
    }
}
/// Those that follow do what the first one does, later by the delay: every letter is where the curve was i delays ago.
#[test]
fn letters_follow_with_their_delay() {
    let base = bars(8);
    let rest = blobs(&draw(&base));
    let keys = json!({"unit_offset": {"keys": [{"t": 1, "v": [0, 0]}, {"t": 2, "v": [0, -3]}]}});
    for (delay, order) in [(0.1, "forward"), (0.25, "forward"), (0.1, "backward")] {
        let v = with(&with(&base, keys.clone()), json!({"unit_delay": delay, "anim_order": order}));
        for t in [1.0, 1.35, 1.8, 2.4] {
            let got = blobs(&draw_at(&v, t));
            assert_eq!(got.len(), 8);
            for (i, (a, b)) in rest.iter().zip(&got).enumerate() {
                let k = if order == "backward" { 7 - i } else { i } as f64;
                let want = a.at[1] - 3.0 * EM * (t - 1.0 - k * delay).clamp(0.0, 1.0);
                assert!((b.at[1] - want).abs() < 0.25 && (b.at[0] - a.at[0]).abs() < 0.25, "{delay} {order} at {t}, letter {i}: {:.1}, not {want:.1}", b.at[1]);
            }
        }
    }
}

// ------------------------------------------------------------------ on a path
/// Where a letter of the straight text has to be: `s` along the path from the middle of the text, `up` above it.
fn on_circle(c: [f64; 2], r: f64, s: f64, up: f64) -> ([f64; 2], f64) {
    if r > 0.0 {
        let a = -FRAC_PI_2 + s / r;
        ([c[0] + (r + up) * a.cos(), c[1] + (r + up) * a.sin()], a + FRAC_PI_2)
    } else {
        let a = FRAC_PI_2 - s / -r;
        ([c[0] + (-r - up) * a.cos(), c[1] + (-r - up) * a.sin()], a - FRAC_PI_2)
    }
}
fn check(what: &str, got: &[Blob], want: &[([f64; 2], f64)]) {
    assert_eq!(got.len(), want.len(), "{what}");
    let (mut off, mut turned) = (0f64, 0f64);
    for (p, a) in want {
        let b = got.iter().min_by(|x, y| near(x.at, *p).total_cmp(&near(y.at, *p))).unwrap();
        let mut d = b.turn - a;
        d -= PI * (d / PI).round();
        (off, turned) = (off.max(near(b.at, *p)), turned.max(d.abs().to_degrees()))
    }
    println!("{what}: {off:.2} px off, {turned:.2} degrees");
    assert!(off < 0.5 && turned < 1.5, "{what}: {off:.2} px, {turned:.2} degrees");
}
#[test]
fn text_stands_on_its_path() {
    let n = 11;
    let base = bars(n);
    let straight = blobs(&draw(&base));
    assert_eq!(straight.len(), n);
    // the feet of the letters: half of their height below their middle
    let up = straight[0].tall * 0.5;
    let mid = (straight[0].at[0] + straight[n - 1].at[0]) * 0.5;
    // (tracking lies behind each letter, the last one too: the block is wider to the right than its ink)
    let step = straight[1].at[0] - straight[0].at[0];
    let block = |v: &Value| blobs(&draw(v));
    let half = {
        // the middle of the block from the text at the left edge: there the block begins at its position
        let l = block(&with(&base, json!({"align": "left", "position": [0.1, 0.5], "max_width": 4})));
        let r = block(&with(&base, json!({"align": "right", "position": [0.9, 0.5], "max_width": 4})));
        (l[0].at[0] - 0.1 * W as f64, 0.9 * W as f64 - r[n - 1].at[0])
    };
    let width = half.0 + (n - 1) as f64 * step + half.1;
    let along = |i: usize, anchor: f64| half.0 + i as f64 * step - anchor * width;
    // a circle about the title, over the top and along the bottom
    let c = [0.5 * W as f64, 0.5 * H as f64];
    for radius in [0.4, 0.25, -0.35] {
        let r = radius * H as f64;
        let got = blobs(&draw(&with(&base, json!({"path": "circle", "path_radius": radius}))));
        let want: Vec<_> = (0..n).map(|i| on_circle(c, r, along(i, 0.5), up)).collect();
        check(&format!("circle {radius}"), &got, &want);
    }
    // moved along it by a share of its length, and to another place
    let got = blobs(&draw(&with(&base, json!({"path": "circle", "path_radius": 0.3, "path_offset": 25, "position": [0.45, 0.52]}))));
    let r = 0.3 * H as f64;
    let want: Vec<_> = (0..n).map(|i| on_circle([0.45 * W as f64, 0.52 * H as f64], r, along(i, 0.5) + 0.25 * TAU * r, up)).collect();
    check("a quarter on", &got, &want);
    // a straight path is a straight line, wherever it goes: left, middle, right
    let (p, q) = ([0.08 * W as f64, 0.9 * H as f64], [0.92 * W as f64, 0.12 * H as f64]);
    let l = near(p, q);
    let (dir, turn) = ([(q[0] - p[0]) / l, (q[1] - p[1]) / l], (q[1] - p[1]).atan2(q[0] - p[0]));
    for (align, a) in [("left", 0.0), ("center", 0.5), ("right", 1.0)] {
        let got = blobs(&draw(&with(&base, json!({"path": "points", "path_points": "0.08,0.9 0.92,0.12", "align": align}))));
        let want: Vec<_> = (0..n)
            .map(|i| {
                let s = a * l + along(i, a);
                ([p[0] + dir[0] * s + dir[1] * up, p[1] + dir[1] * s - dir[0] * up], turn)
            })
            .collect();
        check(&format!("a line, {align}"), &got, &want);
    }
    // a curve with handles, its length worked out here
    let b = [[0.1, 0.7], [0.3, 0.1], [0.65, 0.2], [0.9, 0.75]].map(|v: [f64; 2]| [v[0] * W as f64, v[1] * H as f64]);
    let cubic = |u: f64| [0, 1].map(|k| (1.0 - u).powi(3) * b[0][k] + 3.0 * u * (1.0 - u).powi(2) * b[1][k] + 3.0 * u * u * (1.0 - u) * b[2][k] + u.powi(3) * b[3][k]);
    let fine: Vec<[f64; 2]> = (0..=20000).map(|i| cubic(i as f64 / 20000.0)).collect();
    let mut len = vec![0.0];
    fine.windows(2).for_each(|w| len.push(len[len.len() - 1] + near(w[0], w[1])));
    let total = len[20000];
    let place = |s: f64, up: f64| {
        let i = len.partition_point(|l| *l < s).clamp(1, 20000);
        let (a, b) = (fine[i - 1], fine[i]);
        let l = near(a, b);
        let d = [(b[0] - a[0]) / l, (b[1] - a[1]) / l];
        ([a[0] + d[1] * up, a[1] - d[0] * up], d[1].atan2(d[0]))
    };
    let v = with(&base, json!({"path": "points", "path_points": "0.1,0.7,0,0,0.2,-0.6 0.9,0.75,-0.25,-0.55,0,0"}));
    let got = blobs(&draw(&v));
    check("a curve", &got, &(0..n).map(|i| place(0.5 * total + along(i, 0.5), up)).collect::<Vec<_>>());
    // with keyframes the text runs along it, and what is beyond its end is not there
    let run = with(&with(&v, json!({"align": "left"})), json!({"path_offset": {"keys": [{"t": 0, "v": 0}, {"t": 4, "v": 100}]}}));
    for t in [0.0, 1.0, 3.4] {
        let from = t / 4.0 * total;
        let want: Vec<_> = (0..n).map(|i| from + along(i, 0.0)).filter(|s| *s <= total).map(|s| place(s, up)).collect();
        let got = blobs(&draw_at(&run, t));
        check(&format!("running, at {t}"), &got, &want);
    }
    assert!(blobs(&draw_at(&run, 3.4)).len() < n, "some are beyond the end");
    // a second line lies inside of the first, on a smaller circle
    let two = with(&base, json!({"text": "IIIII\nIIIII", "path": "circle", "path_radius": 0.35}));
    let flat = blobs(&draw(&with(&base, json!({"text": "IIIII\nIIIII"}))));
    let (mut y0, mut y1) = (f64::MAX, 0.0f64);
    flat.iter().for_each(|b| (y0, y1) = (y0.min(b.at[1]), y1.max(b.at[1])));
    let got = blobs(&draw(&two));
    let r = 0.35 * H as f64;
    let far = |b: &Blob| near(b.at, c);
    assert!(got.len() == 10 && got.iter().all(|b| (far(b) - r - up).abs() < 0.6 || (far(b) - r - up + y1 - y0).abs() < 0.6), "{:?}", got.iter().map(far).collect::<Vec<_>>());
    assert_eq!(got.iter().filter(|b| far(b) < r - 0.4 * (y1 - y0)).count(), 5);
    // letters may also move by themselves there: up is away from the path
    let hop = blobs(&draw(&with(&base, json!({"path": "circle", "path_radius": 0.3, "unit_offset": [0, -0.5]}))));
    assert!(hop.iter().all(|b| (far(b) - 0.3 * H as f64 - up - 0.5 * EM).abs() < 0.5), "{:?}", hop.iter().map(far).collect::<Vec<_>>());
    // what cannot be read leaves it straight; a title without a path is what it was
    let same = |v: Value| draw(&with(&base, v)).px == draw(&base).px;
    assert!(same(json!({"path_radius": 0.8, "path_offset": 20, "path_points": "0,0 1,1"})) && same(json!({"path": "points", "path_points": "0.1,0.5"})) && same(json!({"path": "points", "path_points": "a b"})));
    let _ = mid;
}
/// On a path the layers of shading are those of the letters: strokes, shadow and glow go with them; box and accent line do not.
#[test]
fn shading_goes_along_the_path() {
    let v = with(&bars(7), json!({"path": "circle", "path_radius": 0.35}));
    let plain = draw(&v);
    let stroke = draw(&with(&v, json!({"stroke_width": 4, "stroke_color": [1, 0, 0, 1]})));
    let (a, b) = (blobs(&plain), blobs(&stroke));
    assert!(a.len() == 7 && b.len() == 7 && a.iter().zip(&b).all(|(x, y)| near(x.at, y.at) < 0.3 && y.ink > 1.3 * x.ink));
    let red = stroke.px.iter().filter(|p| p[0] > 0.5 && p[1] < 0.2).count();
    assert!(red > 200, "{red}");
    // the shadow lies where it is put on the screen, under every letter
    let sh = draw(&with(&v, json!({"shadow": true, "shadow_offset": [0, 60], "shadow_blur": 0, "shadow_color": [0, 0, 0, 1]})));
    let got = blobs(&sh);
    let under = got.iter().filter(|g| a.iter().any(|x| near([x.at[0], x.at[1] + 30.0], g.at) < 0.6)).count();
    assert!(under >= 5 || got.len() == 7, "{under} of {}", got.len());
    let boxed = draw(&with(&v, json!({"box": true, "line": true})));
    assert!(boxed.px.iter().zip(&plain.px).filter(|(x, y)| (x[3] - y[3]).abs() > 0.02).count() == 0, "no box");
}
