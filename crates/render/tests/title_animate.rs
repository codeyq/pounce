//! title-animate: what is between the start and the rest. Each way in and out that the list of features names, at places of its time, against what it says
//! computed here from the title at rest; every way there is against stored pictures at 25, 50 and 75 % of in and out. Each case names faults, and their
//! pictures have to fail it. POUNCE_WRITE=1 writes the stored pictures; they belong to the fonts of one macOS.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::Image;
use pn_model::schemas::TITLE_ANIMS;
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;
use serde_json::{Value, json};

const W: u32 = 640;
const H: u32 = 360;
const EM: f64 = 90.0 * 360.0 / 1080.0;
const DUR: f64 = 5.0;
const INSIDE: [f64; 5] = [0.1, 0.25, 0.5, 0.75, 0.9];

fn draw(v: &Value, tau: f64) -> Image {
    let mut p = ParamSet::default();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
    }
    let enc = Encoding::new(space("rec709"), 203.0, 100.0);
    let r = Request { params: &p, t: Time::from_secs(tau), tau, dur: DUR, w: W, h: H, enc };
    read_image(&gpu().main, &titles::render_framed(&gpu().main, &r, &[], Time::from_secs(tau), 0.04).unwrap(), "rec709").unwrap()
}
fn with(base: &Value, more: Value) -> Value {
    let mut b = base.clone();
    for (k, v) in more.as_object().unwrap() {
        b[k] = v.clone()
    }
    b
}
/// Letters that stand clear of each other.
fn title(text: &str, tracking: f64) -> Value {
    json!({"text": text, "font": "Helvetica Neue", "weight": 700, "size": 90, "tracking": tracking, "max_width": 4})
}
fn id(anim: &str) -> usize {
    TITLE_ANIMS.iter().position(|a| a.id == anim).unwrap_or_else(|| panic!("{anim}"))
}
/// In or out at a share of its time, which is a second.
fn at(base: &Value, anim: &str, out: bool, p: f64) -> Image {
    let v = if out { json!({"anim_out": id(anim), "anim_out_dur": 1}) } else { json!({"anim_in": id(anim), "anim_in_dur": 1}) };
    let mut v = with(&v, base.clone());
    if v["text"].is_null() {
        v = with(&v, title("Pounce", 0.0))
    }
    draw(&v, if out { DUR - 1.0 + p } else { p })
}
/// Opacity in all, and its middle.
fn ink(i: &Image) -> (f64, [f64; 2]) {
    let (mut s, mut m) = (0.0f64, [0.0f64; 2]);
    for (n, p) in i.px.iter().enumerate() {
        let a = p[3] as f64;
        s += a;
        m[0] += a * ((n as u32 % W) as f64 + 0.5);
        m[1] += a * ((n as u32 / W) as f64 + 0.5);
    }
    (s, m.map(|v| v / s.max(1e-9)))
}
/// Opacity of each letter against its own at rest, and its middle along the line; letters are told by their places at rest.
fn letters(i: &Image, rest: &Image) -> Vec<(f64, f64)> {
    let col = |i: &Image| -> Vec<f64> { (0..W).map(|x| (0..H).map(|y| i.px[(y * W + x) as usize][3] as f64).sum()).collect() };
    let (a, r) = (col(i), col(rest));
    let mut runs: Vec<(usize, usize)> = vec![];
    for x in (0..W as usize).filter(|x| r[*x] > 0.0) {
        match runs.last_mut() {
            Some(l) if l.1 == x => l.1 = x + 1,
            _ => runs.push((x, x + 1)),
        }
    }
    (0..runs.len())
        .map(|n| {
            let from = if n == 0 { 0 } else { (runs[n - 1].1 + runs[n].0) / 2 };
            let to = if n + 1 == runs.len() { W as usize } else { (runs[n].1 + runs[n + 1].0) / 2 };
            let sum = |v: &[f64]| v[from..to].iter().sum::<f64>();
            let mid = (from..to).map(|x| a[x] * (x as f64 + 0.5)).sum::<f64>() / sum(&a).max(1e-9);
            (sum(&a) / sum(&r), mid)
        })
        .collect()
}
fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
fn quint(x: f64) -> f64 {
    1.0 - (1.0 - x).powi(5)
}
fn cubic(x: f64) -> f64 {
    1.0 - (1.0 - x.clamp(0.0, 1.0)).powi(3)
}
fn expo(x: f64) -> f64 {
    (1.0 - 2f64.powf(-10.0 * x)) / (1.0 - 2f64.powf(-10.0))
}
type Check<'a> = dyn Fn(&dyn Fn(f64) -> Image) -> std::result::Result<(), String> + 'a;
/// Right, and not with any of these faults.
fn holds(what: &str, check: &Check, right: &dyn Fn(f64) -> Image, faults: &[(&str, &dyn Fn(f64) -> Image)]) {
    check(right).unwrap_or_else(|e| panic!("{what}: {e}"));
    for (n, f) in faults {
        match check(f) {
            Ok(()) => panic!("{what}: nobody would see the fault '{n}'"),
            Err(e) => println!("{what}, {n}: {e}"),
        }
    }
}

/// Fade: the title as it stands, more and more of it.
#[test]
fn fades() {
    let none = json!({});
    let rest = draw(&title("Pounce", 0.0), 2.0);
    for out in [false, true] {
        let check = |f: &dyn Fn(f64) -> Image| {
            for p in INSIDE {
                let k = if out { 1.0 - smooth(p) } else { smooth(p) };
                let d = f(p).px.iter().zip(&rest.px).map(|(a, b)| (0..4).map(|c| (a[c] as f64 - b[c] as f64 * k).abs()).fold(0.0, f64::max)).fold(0.0, f64::max);
                if d > 0.01 {
                    return Err(format!("{d:.3} off at {p}"));
                }
            }
            let (first, last) = (f(0.0), f(1.0));
            let (first, last) = if out { (last, first) } else { (first, last) };
            let (a, b) = (ink(&first).0, ink(&last).0);
            if a > 0.0 || (b - ink(&rest).0).abs() > 0.5 {
                return Err(format!("ends: {a} {b}"));
            }
            Ok(())
        };
        let go = |p: f64| at(&none, "fade", out, p);
        holds(
            &format!("fade {}", if out { "out" } else { "in" }),
            &check,
            &go,
            &[
                ("none", &|_| rest.clone()),
                ("later by a twentieth", &|p| go((p - 0.05).max(0.0))),
                ("twice as long", &|p| go(p / 2.0)),
                ("the wrong way round", &|p| at(&none, "fade", !out, p)),
                ("letter by letter", &|p| at(&none, "char_fade", out, p)),
                ("it rises too", &|p| at(&none, "rise", out, p)),
            ],
        );
    }
}
/// Rise and slide: from how far it comes, how it gets there, how much of it is seen; on its way out it goes on.
#[test]
fn rises_and_slides() {
    let none = json!({});
    let rest = ink(&draw(&title("Pounce", 0.0), 2.0));
    // (way, offset at the start in ems, how much it is there after which part, ease, how far it goes on)
    type Way = (&'static str, [f64; 2], f64, fn(f64) -> f64, f64);
    let ways: [Way; 5] = [
        ("rise", [0.0, 0.62], 0.55, quint, 0.8),
        ("slide_left", [2.4, 0.0], 0.5, expo, 1.0),
        ("slide_right", [-2.4, 0.0], 0.5, expo, 1.0),
        ("slide_up", [0.0, 2.4], 0.5, expo, 1.0),
        ("slide_down", [0.0, -2.4], 0.5, expo, 1.0),
    ];
    for (way, from, seen, ease, on) in ways {
        for out in [false, true] {
            let check = |f: &dyn Fn(f64) -> Image| {
                for p in INSIDE {
                    let far = if out { -on * p.powi(3) } else { 1.0 - ease(p) };
                    let k = if out { 1.0 - smooth(p) } else { cubic(p / seen) };
                    let (a, m) = ink(&f(p));
                    let want = [rest.1[0] + from[0] * far * EM, rest.1[1] + from[1] * far * EM];
                    if (a / rest.0 - k).abs() > 0.012 {
                        return Err(format!("{:.3} of it at {p}, not {k:.3}", a / rest.0));
                    }
                    if (0..2).any(|c| (m[c] - want[c]).abs() > 0.2) {
                        return Err(format!("at {m:.2?} at {p}, not {want:.2?}"));
                    }
                }
                Ok(())
            };
            let go = |p: f64| at(&none, way, out, p);
            let other = if way == "slide_left" { "slide_right" } else if way == "rise" { "drop" } else { "slide_left" };
            holds(
                &format!("{way} {}", if out { "out" } else { "in" }),
                &check,
                &go,
                &[
                    ("fades only", &|p| at(&none, "fade", out, p)),
                    ("another way", &|p| at(&none, other, out, p)),
                    ("later by a twentieth", &|p| go((p - 0.05).max(0.0))),
                    ("twice as long", &|p| go(p / 2.0)),
                    ("twice as far", &|p| at(&json!({"anim_amount": 200}), way, out, p)),
                    ("evenly", &|p| if out { go(p.sqrt()) } else { at(&json!({"anim_ease": 1}), way, out, p) }),
                    ("the wrong way round", &|p| at(&none, way, !out, p)),
                ],
            );
        }
    }
}
/// Track-in: the letters come apart to their places, each in proportion to how far it is from the middle.
#[test]
fn tracks_in() {
    let base = title("IIIII", 900.0);
    let still = draw(&base, 2.0);
    let rest = letters(&still, &still);
    assert_eq!(rest.len(), 5);
    let middle = (rest[0].1 + rest[4].1) / 2.0;
    for out in [false, true] {
        let check = |f: &dyn Fn(f64) -> Image| {
            for p in [0.4f64, 0.6, 0.8] {
                let track = if out { 0.14 * p.powi(3) } else { -0.16 * (1.0 - quint(p)) };
                for (n, l) in letters(&f(p), &still).into_iter().enumerate() {
                    let want = middle + (rest[n].1 - middle) * (1.0 + track);
                    if l.0 > 0.02 && (l.1 - want).abs() > 0.15 {
                        return Err(format!("letter {n} at {:.2} at {p}, not {want:.2}", l.1));
                    }
                }
                // those in the middle first
                let a: Vec<f64> = letters(&f(p), &still).iter().map(|l| l.0).collect();
                if a[2] < a[1] - 0.01 || a[1] < a[0] - 0.01 || (a[0] - a[4]).abs() > 0.02 || a[2] < 0.05 && !out {
                    return Err(format!("the order {a:.2?} at {p}"));
                }
            }
            Ok(())
        };
        let go = |p: f64| at(&base, "track_in", out, p);
        holds(
            &format!("track {}", if out { "out" } else { "in" }),
            &check,
            &go,
            &[
                ("letters stay where they are", &|p| at(&base, "char_fade", out, p)),
                ("later by a tenth", &|p| go((p - 0.1).max(0.0))),
                ("twice as far", &|p| at(&with(&base, json!({"anim_amount": 200})), "track_in", out, p)),
                ("from outside", &|p| at(&with(&base, json!({"anim_amount": 0})), "track_in", out, p)),
            ],
        );
    }
}
/// Blur: sharper and sharper. The ink of a blurred letter is as much wider as the Gaussian says.
#[test]
fn blurs() {
    let base = title("I", 0.0);
    let spread = |i: &Image| -> f64 {
        let (s, m) = ink(i);
        i.px.iter().enumerate().map(|(n, p)| p[3] as f64 * ((n as u32 % W) as f64 + 0.5 - m[0]).powi(2)).sum::<f64>() / s.max(1e-9)
    };
    let rest = draw(&base, 2.0);
    let (own, all) = (spread(&rest), ink(&rest).0);
    for out in [false, true] {
        let check = |f: &dyn Fn(f64) -> Image| {
            for p in [0.15f64, 0.3, 0.5, 0.7] {
                let sigma = 0.34 * EM * if out { p.powi(3) } else { (1.0 - p).powi(3) };
                let i = f(p);
                let (k, got) = (if out { 1.0 - smooth(p) } else { smooth(p / 0.8) }, (spread(&i) - own).max(0.0).sqrt());
                if (ink(&i).0 / all - k).abs() > 0.02 {
                    return Err(format!("{:.3} of it at {p}, not {k:.3}", ink(&i).0 / all));
                }
                if (got - sigma).abs() > 0.25 + 0.03 * sigma {
                    return Err(format!("{got:.2} pixels soft at {p}, not {sigma:.2}"));
                }
            }
            Ok(())
        };
        let go = |p: f64| at(&base, "blur", out, p);
        holds(
            &format!("blur {}", if out { "out" } else { "in" }),
            &check,
            &go,
            &[
                ("fades only", &|p| at(&base, "fade", out, p)),
                ("half as soft", &|p| at(&with(&base, json!({"anim_amount": 50})), "blur", out, p)),
                ("later by a tenth", &|p| go((p - 0.1).max(0.0))),
                ("the wrong way round", &|p| at(&base, "blur", !out, p)),
            ],
        );
    }
}
/// Typewriter: one letter after the other, whole, in the order they are read; on its way out the last goes first.
#[test]
fn types() {
    let base = title("IIIIIIII", 500.0);
    let still = draw(&base, 2.0);
    for out in [false, true] {
        let check = |f: &dyn Fn(f64) -> Image| {
            for p in [0.06, 0.25, 0.33, 0.5, 0.7, 0.99] {
                let a: Vec<f64> = letters(&f(p), &still).iter().map(|l| l.0).collect();
                for (i, a) in a.iter().enumerate() {
                    let want = if out { 1.0 - smooth((p * 8.0 - (7 - i) as f64) / 0.6) } else { smooth((p * 8.0 - i as f64) / 0.6) };
                    if (a - want).abs() > 0.02 {
                        return Err(format!("{a:.2} of letter {i} at {p}, not {want:.2}"));
                    }
                }
            }
            Ok(())
        };
        let go = |p: f64| at(&base, "typewriter", out, p);
        holds(
            &format!("typewriter {}", if out { "out" } else { "in" }),
            &check,
            &go,
            &[
                ("all at once", &|p| at(&base, "fade", out, p)),
                ("softly", &|p| at(&base, "char_fade", out, p)),
                ("from the other end", &|p| at(&with(&base, json!({"anim_order": 1})), "typewriter", out, p)),
                ("a letter late", &|p| go((p - 0.125).max(0.0))),
                ("by word", &|p| at(&with(&base, json!({"anim_unit": 3})), "typewriter", out, p)),
            ],
        );
    }
}
/// By title, line, word and letter: what belongs together does the same, the rest comes later; in the order that is asked for; as far apart as is asked.
#[test]
fn parts_come_one_after_the_other() {
    let base = title("III II III", 500.0);
    let still = draw(&base, 2.0);
    let words = [0, 0, 0, 1, 1, 2, 2, 2];
    let seen = |v: &Value, p: f64| -> Vec<f64> { letters(&at(v, "fade", false, p), &still).iter().map(|l| l.0).collect() };
    let unit = |u: u32| with(&base, json!({"anim_unit": u}));
    let same = |a: &[f64]| a.iter().all(|v| (v - a[0]).abs() < 0.015);
    // title and line: all of them alike
    let whole = |v: &Value| [0.2, 0.5, 0.8].iter().all(|p| same(&seen(v, *p)));
    // word: alike in a word, later words later
    let by_word = |v: &Value| {
        [0.3, 0.5, 0.7].iter().all(|p| {
            let a = seen(v, *p);
            (0..3).all(|w| same(&a.iter().zip(words).filter(|x| x.1 == w).map(|x| *x.0).collect::<Vec<_>>())) && a[0] > a[3] + 0.04 && a[3] > a[5] + 0.04
        })
    };
    // letter: each later than the one before, until it is there
    let by_letter = |v: &Value, order: &dyn Fn(usize) -> usize| {
        [0.35, 0.5, 0.65].iter().all(|p| {
            let a = seen(v, *p);
            (1..8).all(|i| {
                let (x, y) = (a[order(i - 1)], a[order(i)]);
                x > y + 0.004 || (x - y).abs() < 0.02 && (x > 0.97 || x < 0.03)
            }) && a[order(0)] > a[order(7)] + 0.3
        })
    };
    let fwd = |i: usize| i;
    for (n, v) in [("title", unit(1)), ("line", unit(2)), ("itself", unit(0))] {
        assert!(whole(&v) && !by_word(&v) && !by_letter(&v, &fwd), "{n}");
    }
    assert!(by_word(&unit(3)) && !whole(&unit(3)) && !by_letter(&unit(3), &fwd));
    assert!(by_letter(&unit(4), &fwd) && !by_word(&unit(4)) && !whole(&unit(4)));
    // lines, where there are two of them
    let two = with(&base, json!({"text": "III II III\nIII II III", "line_spacing": 1.6, "anim_unit": 2}));
    let half = |v: &Value, p: f64| {
        let (i, r) = (at(v, "fade", false, p), draw(&with(v, json!({"anim_unit": 0})), 2.0));
        let of = |i: &Image, y: std::ops::Range<u32>| -> f64 { y.flat_map(|y| (0..W).map(move |x| (y * W + x) as usize)).map(|n| i.px[n][3] as f64).sum() };
        [of(&i, 0..H / 2) / of(&r, 0..H / 2), of(&i, H / 2..H) / of(&r, H / 2..H)]
    };
    let (a, b) = (half(&two, 0.5), half(&with(&two, json!({"anim_unit": 1})), 0.5));
    assert!(a[0] > a[1] + 0.1 && (b[0] - b[1]).abs() < 0.01, "{a:?} {b:?}");
    // orders
    let letter = |o: u32| with(&unit(4), json!({"anim_order": o}));
    let back = |i: usize| 7 - i;
    assert!(by_letter(&letter(1), &back) && !by_letter(&letter(0), &back) && !by_letter(&letter(1), &fwd));
    let a = seen(&letter(2), 0.5);
    assert!(a[3] > a[2] + 0.02 && a[2] > a[1] + 0.02 && (0..4).all(|i| (a[i] - a[7 - i]).abs() < 0.015), "from the middle: {a:.2?}");
    let a = seen(&letter(3), 0.5);
    assert!(a[0] > a[1] + 0.02 && a[1] > a[2] + 0.02 && (0..4).all(|i| (a[i] - a[7 - i]).abs() < 0.015), "from the edges: {a:.2?}");
    // spread: none means all at once, more of it further apart
    let apart = |s: u32| {
        let a = seen(&with(&unit(4), json!({"anim_spread": s})), 0.5);
        a[0] - a[7]
    };
    assert!(apart(0).abs() < 0.015 && apart(50) > 0.05 && apart(100) > apart(50) + 0.1, "{} {} {}", apart(0), apart(50), apart(100));
}
/// Duration: the same picture at the same share of it, in and out. Easing: how far it is on its way is what its formula says.
#[test]
fn durations_and_eases() {
    for anim in ["fade", "rise", "track_in", "blur", "typewriter", "word_rise", "char_rise", "slide_left"] {
        for out in [false, true] {
            let (which, length) = if out { ("anim_out", "anim_out_dur") } else { ("anim_in", "anim_in_dur") };
            let go = |d: f64, tau: f64| {
                let v = with(&title("Pounce", 0.0), json!({which: id(anim), length: d}));
                draw(&v, if out { DUR - d + tau } else { tau })
            };
            let apart = |a: &Image, b: &Image| a.px.iter().zip(&b.px).map(|(a, b)| (a[3] - b[3]).abs()).fold(0.0, f32::max);
            for p in [0.2, 0.4] {
                let one = go(1.0, p);
                for d in [0.4, 2.0] {
                    let (same, fault) = (apart(&go(d, d * p), &one), apart(&go(d, p.min(d)), &one));
                    assert!(same < 0.004, "{anim} {out}: {same} of {d} s at {p}");
                    // were the duration ignored, the moment would be the same and not the share
                    assert!(fault > 0.05, "{anim} {out}: a duration that is ignored is not seen ({fault})");
                }
            }
        }
    }
    let rest = ink(&draw(&title("Pounce", 0.0), 2.0)).1;
    let back = |x: f64| 1.0 + 2.5 * (x - 1.0).powi(3) + 1.5 * (x - 1.0).powi(2);
    let elastic = |x: f64| 1.0 - 2f64.powf(-9.0 * x) * (1.0 - x.powi(3)) * (std::f64::consts::TAU * 2.4 * x).cos();
    // Penner's easeOutBounce
    let bounce = |x: f64| {
        let (n, d) = (7.5625, 2.75);
        if x < 1.0 / d { n * x * x } else if x < 2.0 / d { n * (x - 1.5 / d).powi(2) + 0.75 } else if x < 2.5 / d { n * (x - 2.25 / d).powi(2) + 0.9375 } else { n * (x - 2.625 / d).powi(2) + 0.984375 }
    };
    let in_out = |x: f64| x * x * x * (x * (x * 6.0 - 15.0) + 10.0);
    let eases: [(u32, &dyn Fn(f64) -> f64); 6] = [(1, &|x| x), (2, &quint), (3, &in_out), (4, &back), (5, &elastic), (6, &bounce)];
    let way = |e: u32, p: f64| 1.0 - (ink(&at(&json!({"anim_ease": e}), "rise", false, p)).1[1] - rest[1]) / (0.62 * EM);
    let off = |e: u32, f: &dyn Fn(f64) -> f64| [0.2, 0.35, 0.5, 0.65, 0.8].iter().map(|p| (way(e, *p) - f(*p)).abs()).fold(0.0, f64::max);
    for (e, f) in eases {
        let d = off(e, f);
        println!("ease {e}: {d:.4}");
        assert!(d < 0.008, "ease {e}: {d}");
        for (o, _) in eases.iter().filter(|o| o.0 != e) {
            assert!(off(*o, f) > 0.05, "ease {o} for {e} would not be seen");
        }
    }
}

// ------------------------------------------------------------------ every way there is
const GW: usize = 32;
const GH: usize = 18;
const SHARES: [f64; 3] = [0.25, 0.5, 0.75];
/// A small picture: the opacity of 20 x 20 pixels each, in 255.
fn small(i: &Image) -> Vec<i32> {
    let n = (W as usize / GW, H as usize / GH);
    (0..GW * GH)
        .map(|k| {
            let (x, y) = (k % GW * n.0, k / GW * n.1);
            let s: f32 = (0..n.0 * n.1).map(|j| i.px[(y + j / n.0) * W as usize + x + j % n.0][3]).sum();
            (s / (n.0 * n.1) as f32 * 255.0).round() as i32
        })
        .collect()
}
/// Every way in and out at 25, 50 and 75 % of its time is what it was; a tenth of its time later is another picture.
#[test]
fn every_way_is_as_stored() {
    let dir = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/tests/stored"));
    let system = String::from_utf8_lossy(&std::process::Command::new("/usr/bin/sw_vers").arg("-buildVersion").output().unwrap().stdout).trim().to_string();
    let write = std::env::var_os("POUNCE_WRITE").is_some();
    let file = dir.join("title-animations.png");
    let base = json!({"text": "光是 Light 01\n第二行 second", "font": "PingFang SC", "weight": 700, "size": 130, "line_spacing": 1.4, "max_width": 4});
    let n = TITLE_ANIMS.len();
    let shot = |a: usize, k: usize, late: f64| small(&at(&base, TITLE_ANIMS[a].id, k >= 3, SHARES[k % 3] + late));
    let (w, h) = (GW * 6, GH * n);
    if write {
        let mut px = vec![[0.0, 0.0, 0.0, 1.0f32]; w * h];
        for a in 0..n {
            for k in 0..6 {
                for (i, v) in shot(a, k, 0.0).into_iter().enumerate() {
                    px[(a * GH + i / GW) * w + k * GW + i % GW] = [v as f32 / 255.0, v as f32 / 255.0, v as f32 / 255.0, 1.0]
                }
            }
        }
        let img = Image { w: w as u32, h: h as u32, px, color_space: "srgb".into() };
        pn_media::save_image(&file, &img, pn_media::ImageFormat::Png8, 1.0).unwrap();
        return;
    }
    if include_str!("stored/system.txt").trim() != system {
        eprintln!("pictures of another macOS, not compared");
        return;
    }
    let was = pn_media::load_image(&file).unwrap();
    assert_eq!((was.w as usize, was.h as usize), (w, h));
    let stored = |a: usize, k: usize| -> Vec<i32> {
        (0..GW * GH).map(|i| (was.px[(a * GH + i / GW) * w + k * GW + i % GW][0] * 255.0).round() as i32).collect()
    };
    let apart = |a: &[i32], b: &[i32]| a.iter().zip(b).map(|(a, b)| (a - b).abs()).max().unwrap();
    let (mut most, mut least, mut alike) = ((0, String::new()), (255, String::new()), (255, String::new()));
    for a in 1..n {
        for out in [0, 3] {
            let name = format!("{} {}", TITLE_ANIMS[a].id, if out == 3 { "out" } else { "in" });
            let mut late = 0;
            for k in out..out + 3 {
                let d = apart(&shot(a, k, 0.0), &stored(a, k));
                if d > most.0 {
                    most = (d, name.clone())
                }
                assert!(d <= 1, "{name} at {:.0} %: {d} of 255", SHARES[k % 3] * 100.0);
                late = late.max(apart(&shot(a, k, 0.1), &stored(a, k)))
            }
            // a tenth of its time later is another picture, in one of the three at least (some are nearly there at three quarters)
            if late < least.0 {
                least = (late, name.clone())
            }
            // and so is every other way
            for b in (1..n).filter(|b| *b != a) {
                let d = (out..out + 3).map(|k| apart(&stored(a, k), &stored(b, k))).max().unwrap();
                if d < alike.0 {
                    alike = (d, format!("{name}, {}", TITLE_ANIMS[b].id))
                }
            }
        }
    }
    println!("the most: {} ({}); a tenth later at least {} ({}); another way at least {} ({})", most.0, most.1, least.0, least.1, alike.0, alike.1);
    // a right one may be 1 off (it was 0): a wrong one has to be seen beyond twice that (a tenth later 25 and more; the two that are most alike 4)
    assert!(least.0 > 2, "{}: a tenth of its time later is not seen ({})", least.1, least.0);
    assert!(alike.0 > 2, "{}: one for the other is not seen ({})", alike.1, alike.0);
}
