//! Dissolves and dips against their definition, through the whole plan: two clips of different cameras on a cut, every place on the cut, every
//! course, every output. The reference is made of the clips alone and of plain arithmetic.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const R: FrameRate = FrameRate::new(24, 1);
const W: u32 = 192;
const H: u32 = 108;
/// Where the two clips meet, frames.
const CUT: i64 = 60;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
/// Two clips of 60 frames with this on their cut, each of its own camera.
struct Film {
    p: ProjectRef,
    s: SequenceRef,
    rate: FrameRate,
}
impl Film {
    fn new(spaces: [&str; 2], output: &str, t: Option<Transition>) -> Film {
        Film::rated(R, spaces, output, t)
    }
    /// A timeline of another rate, with media of the same.
    fn rated(rate: FrameRate, spaces: [&str; 2], output: &str, t: Option<Transition>) -> Film {
        let f = |n: i64| rate.from_frame(n);
        let mut p = Project::default();
        p.color.output = output.into();
        if matches!(output, "pq" | "hlg") {
            p.color.peak_nits = 1000.0;
        }
        let clips = [0, 1].map(|k| {
            let space = spaces[k];
            let v = VideoStream {
                width: W,
                height: H,
                coded_w: W,
                coded_h: H,
                par: 1.0,
                rate,
                frames: 900,
                duration: f(900),
                bit_depth: 10,
                chroma: 444,
                ..Default::default()
            };
            let info = MediaInfo { duration: f(900), color_space: space.into(), range_hint: -1, video: vec![v], ..Default::default() };
            let name = ["a", "b"][k];
            let media = p.add_media(MediaItem { name: name.into(), path: format!("/{name}"), info, ..Default::default() });
            Clip { id: p.new_id(), media, dur: f(CUT), src_in: f(100), ..Default::default() }
        });
        let [a, mut b] = clips;
        (b.start, b.head) = (f(CUT), t);
        let t = Track { id: p.new_id(), clips: vec![Arc::new(a), Arc::new(b)], ..Default::default() };
        let s = p.add_sequence(Sequence { width: W, height: H, rate, video: vec![Arc::new(t)], ..Default::default() });
        let p = Arc::new(p);
        let s = p.seq(s).unwrap().clone();
        Film { p, s, rate }
    }
    fn at(&self, n: i64) -> Pic {
        render_at(&self.p, &self.s, self.rate.from_frame(n), &opts(W, H), &pictures)
    }
}
fn pictures(n: &Need) -> Option<FrameRef> {
    Some(scene_frame(if n.path == "/a" { Scene::Portrait } else { Scene::Vista }, W as usize, H as usize))
}
fn transition(kind: &str, n: i64, align: f32, v: &Value) -> Transition {
    let s = schemas::transition(kind).unwrap();
    let mut t = Transition { kind: kind.into(), dur: f(n), align, ..Default::default() };
    for (k, x) in v.as_object().unwrap() {
        t.params.set_json(s, k, x, None).unwrap()
    }
    t
}
/// How a course runs, by its formula.
fn course(id: &str, x: f32) -> f32 {
    match id {
        "smooth" => x * x * (3.0 - 2.0 * x),
        "s_curve" => x * x * x * (x * (x * 6.0 - 15.0) + 10.0),
        "ease_in" => x * x,
        "ease_out" => 1.0 - (1.0 - x) * (1.0 - x),
        "custom" => bezier_ease(0.8, 0.1, 0.3, 0.9, x),
        _ => x,
    }
}
/// The same for a dip, whose own course starts and ends softly.
fn dipped(id: &str, x: f32) -> f32 {
    course(if id == "auto" { "smooth" } else { id }, x)
}
fn eased(id: &str) -> Value {
    if id == "custom" { json!({"ease": id, "ease_from": [0.8, 0.1], "ease_to": [0.3, 0.9]}) } else { json!({"ease": id}) }
}
const EASES: [&str; 7] = ["auto", "linear", "smooth", "s_curve", "ease_in", "ease_out", "custom"];
const PLACES: [(&str, f32); 3] = [("start", 0.0), ("center", 0.5), ("end", 1.0)];
const OUTPUTS: [&str; 4] = ["rec709", "display-p3", "pq", "hlg"];
const CAMERAS: [[&str; 2]; 3] = [["slog3-sgamut3cine", "rec709"], ["nlog", "hlg"], ["applelog", "dlogm"]];

fn pq_to_light(v: f32) -> f32 {
    let (m1, m2, c1, c2, c3) = (0.159_301_76f32, 78.84375f32, 0.8359375f32, 18.851_563f32, 18.6875f32);
    let e = v.max(0.0).powf(1.0 / m2);
    ((e - c1).max(0.0) / (c2 - c3 * e)).powf(1.0 / m1)
}
fn light_to_pq(y: f32) -> f32 {
    let (m1, m2, c1, c2, c3) = (0.159_301_76f32, 78.84375f32, 0.8359375f32, 18.851_563f32, 18.6875f32);
    let p = y.max(0.0).powf(m1);
    ((c1 + c2 * p) / (1.0 + c3 * p)).powf(m2)
}
/// Largest difference from what it should be, and where.
fn off(got: &Pic, want: impl Fn(usize) -> [f32; 3]) -> f32 {
    got.px
        .iter()
        .enumerate()
        .flat_map(|(i, c)| {
            let w = want(i);
            (0..3).map(move |k| (c[k] - w[k]).abs())
        })
        .fold(0.0, f32::max)
}
/// Each side is first what it is alone in the managed picture, whatever camera it comes from; then the two are mixed, as much as the course has
/// them at the middle of the frame. The frame in the middle is half and half.
#[test]
fn a_dissolve_is_a_mix_of_what_both_clips_are() {
    let mut worst = 0.0f32;
    for output in OUTPUTS {
        for cameras in CAMERAS {
            let cut = Film::new(cameras, output, None);
            let (a, b) = (cut.at(10), cut.at(100));
            assert!(psnr(&a, &b) < 30.0, "the two must differ for this test");
            // every course in one place, every place with one course
            let cases = EASES.iter().map(|e| (*e, PLACES[1])).chain(PLACES.iter().map(|p| ("smooth", *p)));
            for (ease, (place, align)) in cases {
                for n in [12i64, 13] {
                    let film = Film::new(cameras, output, Some(transition("cross_dissolve", n, align, &eased(ease))));
                    let before = edit::frames_before(n, align as f64);
                    assert_eq!(
                        before,
                        match place {
                            "start" => 0,
                            "end" => n,
                            _ => n / 2,
                        },
                        "{place}"
                    );
                    // beside it lie the clips themselves
                    assert!(film.at(CUT - before - 1).px == a.px && film.at(CUT - before + n).px == b.px, "{place} {n}");
                    for k in 0..n {
                        let e = course(ease, (k as f32 + 0.5) / n as f32);
                        let got = film.at(CUT - before + k);
                        let d = off(&got, |i| std::array::from_fn(|c| a.px[i][c] + (b.px[i][c] - a.px[i][c]) * e));
                        worst = worst.max(d);
                        assert!(d < 1.5 / 1023.0, "{cameras:?} to {output}, {ease} at {place}, frame {k} of {n}: {d}");
                        if n == 13 && k == 6 && ease != "custom" && !ease.starts_with("ease") {
                            assert!((e - 0.5).abs() < 1e-6);
                            let d = off(&got, |i| std::array::from_fn(|c| (a.px[i][c] + b.px[i][c]) * 0.5));
                            assert!(d < 1.5 / 1023.0, "the middle is half and half: {d}");
                        }
                    }
                }
            }
        }
    }
    println!("cross dissolve: largest difference from the mix {:.2} of 1023", worst * 1023.0);
}
/// The middle, in frames of a timeline: at odd lengths the middle frame is exactly half of each clip; at even lengths the two middle frames lie on
/// either side of it, as far one as the other, and add up to the two clips. So does every other frame with its counterpart. Wherever the cut lies in
/// it, at every rate, and for every course that is the same from both ends.
#[test]
fn the_middle_of_a_dissolve_is_half_of_each() {
    const CODE: f32 = 1.0 / 1023.0;
    let (mut half, mut pair) = (0.0f32, 0.0f32);
    for rate in [FrameRate::new(24, 1), FrameRate::new(25, 1), FrameRate::new(30000, 1001), FrameRate::new(60000, 1001)] {
        for (output, cameras) in [("rec709", CAMERAS[0]), ("pq", CAMERAS[1])] {
            let cut = Film::rated(rate, cameras, output, None);
            let (a, b) = (cut.at(10), cut.at(100));
            assert!(psnr(&a, &b) < 30.0, "the two must differ for this test");
            for n in [1i64, 2, 3, 4, 5, 12, 13, 24, 25, 30, 31] {
                for (place, align) in PLACES {
                    let ease = ["auto", "smooth", "s_curve"][n as usize % 3];
                    let t = Transition { dur: rate.from_frame(n), ..transition("cross_dissolve", n, align, &eased(ease)) };
                    let film = Film::rated(rate, cameras, output, Some(t));
                    let first = CUT - edit::frames_before(n, align as f64);
                    let what = || format!("{output}, {rate:?}, {n} frames, {place}, {ease}");
                    assert!(film.at(first - 1).px == a.px && film.at(first + n).px == b.px, "{}: it is as long as it says", what());
                    if n % 2 == 1 {
                        let d = off(&film.at(first + n / 2), |i| std::array::from_fn(|c| (a.px[i][c] + b.px[i][c]) * 0.5));
                        half = half.max(d);
                        assert!(d < CODE, "{}: the middle is off by {} of 1023", what(), d * 1023.0);
                    }
                    // the middle pair, and one further out
                    for k in [(n - 1) / 2, (n - 1) / 4] {
                        let (x, y) = (film.at(first + k), film.at(first + n - 1 - k));
                        let d = off(&x, |i| std::array::from_fn(|c| a.px[i][c] + b.px[i][c] - y.px[i][c]));
                        pair = pair.max(d);
                        assert!(
                            d < CODE,
                            "{}: frames {k} and {} add up to {} of 1023 more or less than the clips",
                            what(),
                            n - 1 - k,
                            d * 1023.0
                        );
                        if n % 2 == 0 && k == (n - 1) / 2 {
                            // the one before the middle has more of the clip that leaves
                            let share = |p: &Pic| {
                                let (mut top, mut all) = (0.0f64, 0.0f64);
                                for i in 0..p.px.len() {
                                    for c in 0..3 {
                                        let w = (b.px[i][c] - a.px[i][c]) as f64;
                                        top += (p.px[i][c] - a.px[i][c]) as f64 * w;
                                        all += w * w
                                    }
                                }
                                top / all
                            };
                            let (u, v) = (share(&x), share(&y));
                            let want = course(ease, (k as f32 + 0.5) / n as f32) as f64;
                            assert!(
                                u < 0.5 && v > 0.5 && (u + v - 1.0).abs() < 1e-3 && (u - want).abs() < 1e-3,
                                "{}: {u} and {v}, not {want}",
                                what()
                            );
                        }
                    }
                }
            }
        }
    }
    println!(
        "cross dissolve: the middle frame is off by {:.2} of 1023 at most, two frames that belong together by {:.2}",
        half * 1023.0,
        pair * 1023.0
    );
}
/// The same in light, where that is chosen: against the transfer functions of BT.1886 and ST 2084 written out here.
#[test]
fn a_dissolve_in_light_is_a_mix_of_light() {
    let mut worst = 0.0f32;
    for (output, down, up) in [
        ("rec709", (|v: f32| v.max(0.0).powf(2.4)) as fn(f32) -> f32, (|v: f32| v.max(0.0).powf(1.0 / 2.4)) as fn(f32) -> f32),
        ("pq", pq_to_light, light_to_pq),
    ] {
        let cut = Film::new(CAMERAS[0], output, None);
        let (a, b) = (cut.at(10), cut.at(100));
        for ease in ["auto", "smooth"] {
            let mut v = eased(ease);
            v["light"] = json!("linear");
            let film = Film::new(CAMERAS[0], output, Some(transition("cross_dissolve", 13, 0.5, &v)));
            for k in 0..13 {
                let e = course(ease, (k as f32 + 0.5) / 13.0);
                let d = off(&film.at(CUT - 6 + k), |i| std::array::from_fn(|c| up(down(a.px[i][c]) * (1.0 - e) + down(b.px[i][c]) * e)));
                worst = worst.max(d);
                assert!(d < 3.0 / 1023.0, "{output}, {ease}, frame {k}: {d}");
            }
        }
    }
    println!("in light: largest difference from the mix {:.2} of 1023", worst * 1023.0);
}
/// A solid picture of a colour, made by the generator in the same project: what "this colour" is in an output.
fn colour(output: &str, c: [f32; 4]) -> [f32; 3] {
    let film = Film::new(CAMERAS[0], output, None);
    let mut p = (*film.p).clone();
    let mut g = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: f(50), ..Default::default() };
    g.gen_params.set(schemas::generator("solid").unwrap(), "color", c, None).unwrap();
    let t = Track { id: p.new_id(), clips: vec![Arc::new(g)], ..Default::default() };
    let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(t)], ..Default::default() });
    let p = Arc::new(p);
    let s = p.seq(s).unwrap().clone();
    let c = render_at(&p, &s, f(5), &opts(W, H), &pictures).at(W as usize / 2, H as usize / 2);
    [c[0], c[1], c[2]]
}
/// The middle of a dip without a hold, in frames of a timeline: even or odd, between clips or from and to nothing, some frame is the colour and
/// nothing else.
#[test]
fn the_middle_of_a_dip_is_its_colour() {
    let mut bad = vec![];
    for (output, c) in [("rec709", [0.0, 0.0, 0.0, 1.0]), ("rec709", [1.0, 1.0, 1.0, 1.0]), ("pq", [0.85, 0.2, 0.1, 1.0])] {
        let want = colour(output, c);
        for ease in ["auto", "linear"] {
            for n in [1i64, 2, 3, 4, 6, 12, 13, 24, 25] {
                let mut v = eased(ease);
                v["color"] = json!(c);
                let between = Film::new(CAMERAS[0], output, Some(transition("dip_to_color", n, 0.5, &v)));
                let free = alone(output, n, &v);
                for (what, film, first) in
                    [("between clips", &between, CUT - n / 2), ("from nothing", &free, 0), ("to nothing", &free, CUT - n)]
                {
                    let clear = RenderOpts { transparent: true, ..opts(W, H) };
                    let d = (0..n)
                        .map(|k| {
                            let p = render_at(&film.p, &film.s, f(first + k), &clear, &pictures);
                            let cover = p.px.iter().map(|c| 1.0 - c[3]).fold(0.0, f32::max);
                            off(&p, |_| want).max(cover)
                        })
                        .fold(f32::MAX, f32::min);
                    if d > 1.0 / 1023.0 {
                        bad.push(format!("{output} {c:?} {ease} {n} frames {what}: {:.0} codes of 1023", d * 1023.0));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "the nearest frame is off in {} of 162 cases:\n{}", bad.len(), bad.join("\n"));
}
/// Any colour, in every output, with any shares and any hold: the middle is exactly that colour, for as many frames as it is held and at least one;
/// on the way there and back the mix is what the course says, mirrored.
#[test]
fn a_dip_goes_through_its_colour() {
    let colours = [[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0], [0.85, 0.2, 0.1, 1.0], [0.1, 0.35, 0.9, 1.0]];
    let mut worst = 0.0f32;
    for output in OUTPUTS {
        let cut = Film::new(CAMERAS[0], output, None);
        let (a, b) = (cut.at(10), cut.at(100));
        for (ci, c) in colours.into_iter().enumerate() {
            let want = colour(output, c);
            let cases: [(i64, f32, f32, &str); 6] = [
                (12, 50.0, 0.0, "auto"),
                (13, 50.0, 0.0, "smooth"),
                (24, 30.0, 4.0, "ease_in"),
                (24, 70.0, 5.0, "custom"),
                (2, 50.0, 0.0, "auto"),
                (9, 0.0, 3.0, "linear"),
            ];
            for (n, out, hold, ease) in cases {
                let mut v = eased(ease);
                (v["color"], v["out"], v["hold"]) = (json!(c), json!(out), json!(hold));
                let (_, align) = PLACES[ci % 3];
                let film = Film::new(CAMERAS[0], output, Some(transition("dip_to_color", n, align, &v)));
                let first = CUT - edit::frames_before(n, align as f64);
                let held = hold.max(1.0) / n as f32;
                let (o, back) = ((1.0 - held) * out / 100.0, (1.0 - held) * out / 100.0 + held);
                let mut full = 0;
                for k in 0..n {
                    let x = (k as f32 + 0.5) / n as f32;
                    let (w, side) = if x < o - 1e-5 {
                        (dipped(ease, x / o), &a)
                    } else if x < back + 1e-5 {
                        (1.0, &a)
                    } else {
                        (1.0 - dipped(ease, (x - back) / (1.0 - back)), &b)
                    };
                    let got = film.at(first + k);
                    let d = off(&got, |i| std::array::from_fn(|j| side.px[i][j] + (want[j] - side.px[i][j]) * w));
                    worst = worst.max(d);
                    assert!(
                        d < 2.0 / 1023.0,
                        "{output} {c:?}, {ease} out {out} hold {hold}, frame {k} of {n}: {d} (share of the colour {w})"
                    );
                    if off(&got, |_| want) < 1.0 / 1023.0 {
                        full += 1
                    }
                }
                let at_least = (hold as i64).max(1);
                assert!(
                    (at_least..=at_least + 2).contains(&full),
                    "{output} {c:?} out {out} hold {hold} of {n}: {full} frames of the colour"
                );
                assert!(film.at(first - 1).px == a.px && film.at(first + n).px == b.px);
            }
        }
        if output == "pq" {
            // reference white of BT.2408: 203 nits
            let white = colour(output, [1.0; 4])[0];
            assert!((white - light_to_pq(0.0203)).abs() < 2e-3, "{white}");
        }
        if !matches!(output, "pq" | "hlg") {
            continue;
        }
        // the white of the timeline is the white of what is chosen by hand  the rule of 2026-11-25)
        for paper in [100.0f32, 300.0] {
            let v = json!({"color": [1.0, 1.0, 1.0, 1.0]});
            let film = Film::new(CAMERAS[0], output, Some(transition("dip_to_color", 13, 0.5, &v)));
            let mut p = (*film.p).clone();
            p.color.paper_white = paper;
            let mut g = p.clone();
            let got = render_at(&Arc::new(p), &film.s, f(CUT), &opts(W, H), &pictures);
            let mut c = Clip { id: g.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: f(50), ..Default::default() };
            c.gen_params.set(schemas::generator("solid").unwrap(), "color", [1.0; 4], None).unwrap();
            let t = Track { id: g.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
            let s = g.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(t)], ..Default::default() });
            let (g, s) = (Arc::new(g.clone()), g.seq(s).unwrap().clone());
            let want = render_at(&g, &s, f(5), &opts(W, H), &pictures).at(9, 9);
            let d = off(&got, |_| [want[0], want[1], want[2]]);
            assert!(d < 1.5 / 1023.0, "{output}, reference white {paper} nits: {:?}, a solid of that white is {want:?}", got.px[0]);
        }
    }
    println!("dip to colour: largest difference from its formula {:.2} of 1023", worst * 1023.0);
}

/// One clip alone with a dip at its head and one at its tail: from and to nothing. `narrow`: it covers the middle third of the frame only.
fn alone(output: &str, n: i64, v: &Value) -> Film {
    let film = Film::new(CAMERAS[0], output, None);
    let mut p = (*film.p).clone();
    let mut c = (*film.s.video[0].clips[0]).clone();
    let t = transition("dip_to_color", n, 0.5, v);
    (c.head, c.tail) = (Some(t.clone()), Some(t));
    let t = Track { id: p.new_id(), clips: vec![Arc::new(c)], ..Default::default() };
    let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(t)], ..Default::default() });
    let p = Arc::new(p);
    let s = p.seq(s).unwrap().clone();
    Film { p, s, rate: R }
}
/// From nothing and to nothing: the colour comes over what lies below, covers it completely in the middle, and gives way to the picture.
#[test]
fn a_dip_from_and_to_nothing_reaches_its_colour() {
    for output in ["rec709", "pq"] {
        for c in [[1.0, 1.0, 1.0, 1.0], [0.85, 0.2, 0.1, 1.0]] {
            let want = colour(output, c);
            for (n, hold, ease) in [(12i64, 0.0f32, "auto"), (13, 0.0, "smooth"), (24, 4.0, "ease_in"), (2, 0.0, "auto")] {
                let mut v = eased(ease);
                (v["color"], v["hold"]) = (json!(c), json!(hold));
                let film = alone(output, n, &v);
                let picture = film.at(30);
                let clear = RenderOpts { transparent: true, ..opts(W, H) };
                let at = |k: i64| render_at(&film.p, &film.s, f(k), &clear, &pictures);
                let held = hold.max(1.0) / n as f32;
                let (o, back) = ((1.0 - held) * 0.5, (1.0 - held) * 0.5 + held);
                for (tail, first) in [(false, 0), (true, CUT - n)] {
                    let mut full = 0;
                    for k in 0..n {
                        let x = (k as f32 + 0.5) / n as f32;
                        // how much of the colour, and whether the picture is what it mixes with (else nothing)
                        let (w, shown) = if x < o - 1e-5 {
                            (dipped(ease, x / o), tail)
                        } else if x < back + 1e-5 {
                            (1.0, false)
                        } else {
                            (1.0 - dipped(ease, (x - back) / (1.0 - back)), !tail)
                        };
                        let got = at(first + k);
                        let side = |i: usize| if shown { picture.px[i] } else { [0.0; 4] };
                        let d = off(&got, |i| std::array::from_fn(|j| side(i)[j] * (1.0 - w) + want[j] * w));
                        assert!(
                            d < 2.5 / 1023.0,
                            "{output} {c:?} {ease} hold {hold}, tail {tail}, frame {k} of {n}: {d} (share of the colour {w})"
                        );
                        let cover = |i: usize| side(i)[3] * (1.0 - w) + w;
                        assert!(got.px.iter().enumerate().all(|(i, c)| (c[3] - cover(i)).abs() < 4e-3), "coverage, frame {k} of {n}");
                        full += (off(&got, |_| want) < 1.0 / 1023.0 && got.px.iter().all(|c| c[3] > 0.999)) as i64;
                    }
                    let at_least = (hold as i64).max(1);
                    assert!(
                        (at_least..=at_least + 2).contains(&full),
                        "{output} {c:?} hold {hold} of {n}, tail {tail}: {full} frames of the colour"
                    );
                }
            }
        }
    }
}
/// Pictures that do not cover the whole frame (an upright clip, a title): in the middle the colour is complete wherever one of the two was or will
/// be, and at the ends only they themselves are there.
#[test]
fn a_dip_of_narrow_pictures_is_complete_where_they_are() {
    let o = RenderOpts { transparent: true, ..opts(W, H) };
    let narrow = |n: &Need| {
        let from = if n.path == "/a" { 0.0 } else { 1.0 };
        Some(frame_rgba(&Pic::from_fn(W as usize, H as usize, move |x, _, _, _| {
            if (from..from + 0.6).contains(&x) { [0.2, 0.6, 0.3, 1.0] } else { [0.0; 4] }
        })))
    };
    for n in [12i64, 13] {
        let v = json!({"color": [1.0, 1.0, 1.0, 1.0]});
        let film = Film::new(["rec709", "rec709"], "rec709", Some(transition("dip_to_color", n, 0.5, &v)));
        let at = |k: i64| render_at(&film.p, &film.s, f(k), &o, &narrow);
        // pixels of the frame, in frame heights: A 0..0.6, B 1.0..1.6
        let px = |p: &Pic, x: f32| p.at((x * H as f32) as usize, H as usize / 2);
        let first = CUT - n / 2;
        let mid = [n / 2 - 1, n / 2].map(|k| at(first + k));
        assert!(
            mid.iter().any(|p| [0.3, 1.3].iter().all(|x| px(p, *x).iter().all(|c| *c > 0.999))),
            "{n}: {:?}",
            mid.map(|p| [px(&p, 0.3), px(&p, 1.3)])
        );
        let held = 1.0 / n as f32;
        for k in 0..n {
            let (p, x) = (at(first + k), (k as f32 + 0.5) / n as f32);
            let (o, back) = ((1.0 - held) * 0.5, (1.0 - held) * 0.5 + held);
            // what is not there yet, or no longer, comes and goes with the colour
            let (a, b) = if x < o - 1e-5 {
                (1.0, dipped("auto", x / o))
            } else if x < back + 1e-5 {
                (1.0, 1.0)
            } else {
                (1.0 - dipped("auto", (x - back) / (1.0 - back)), 1.0)
            };
            let (da, db) = (px(&p, 0.3)[3] - a, px(&p, 1.3)[3] - b);
            assert!(da.abs() < 4e-3 && db.abs() < 4e-3, "{n} {k}: {da} {db}");
            assert!(px(&p, 0.8)[3] == 0.0, "where neither is, nothing comes");
        }
    }
}
