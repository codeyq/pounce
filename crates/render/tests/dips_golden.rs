//! Dips against their definition, through the whole plan, in frames of a timeline: the colour is reached completely, whatever the length is, between
//! clips and from and to nothing, for pictures that do not fill the frame, and its white is the white of the timeline. The reference is made of the
//! clips alone, of a solid generator and of plain arithmetic.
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
const CAMERAS: [&str; 2] = ["slog3-sgamut3cine", "rec709"];
const OUTPUTS: [&str; 4] = ["rec709", "display-p3", "pq", "hlg"];
const CODE: f32 = 1.0 / 1023.0;
fn f(n: i64) -> Time {
    R.from_frame(n)
}
fn project(output: &str) -> Project {
    let mut p = Project::default();
    p.color.output = output.into();
    if matches!(output, "pq" | "hlg") {
        p.color.peak_nits = 1000.0;
    }
    p
}
fn timeline(mut p: Project, clips: Vec<Clip>) -> Film {
    let t = Track { id: p.new_id(), clips: clips.into_iter().map(Arc::new).collect(), ..Default::default() };
    let s = p.add_sequence(Sequence { width: W, height: H, rate: R, video: vec![Arc::new(t)], ..Default::default() });
    let p = Arc::new(p);
    let s = p.seq(s).unwrap().clone();
    Film { p, s }
}
struct Film {
    p: ProjectRef,
    s: SequenceRef,
}
impl Film {
    /// Two clips of 60 frames with this on their cut, each of its own camera.
    fn cut(mut p: Project, spaces: [&str; 2], t: Option<Transition>) -> Film {
        let [a, mut b] = [0, 1].map(|k| clip(&mut p, ["/a", "/b"][k], spaces[k]));
        (b.start, b.head) = (f(CUT), t);
        timeline(p, vec![a, b])
    }
    /// One clip with this at its head and at its tail: from and to nothing.
    fn alone(mut p: Project, t: Transition) -> Film {
        let mut c = clip(&mut p, "/a", CAMERAS[0]);
        (c.head, c.tail) = (Some(t.clone()), Some(t));
        timeline(p, vec![c])
    }
    fn at(&self, n: i64) -> Pic {
        render_at(&self.p, &self.s, f(n), &opts(W, H), &pictures)
    }
    fn clear(&self, n: i64) -> Pic {
        render_at(&self.p, &self.s, f(n), &RenderOpts { transparent: true, ..opts(W, H) }, &pictures)
    }
}
fn clip(p: &mut Project, path: &str, space: &str) -> Clip {
    let v = VideoStream {
        width: W,
        height: H,
        coded_w: W,
        coded_h: H,
        par: 1.0,
        rate: R,
        frames: 900,
        duration: f(900),
        bit_depth: 10,
        chroma: 444,
        ..Default::default()
    };
    let info = MediaInfo { duration: f(900), color_space: space.into(), range_hint: -1, video: vec![v], ..Default::default() };
    let media = p.add_media(MediaItem { name: path.into(), path: path.into(), info, ..Default::default() });
    Clip { id: p.new_id(), media, dur: f(CUT), src_in: f(100), ..Default::default() }
}
fn pictures(n: &Need) -> Option<FrameRef> {
    Some(scene_frame(if n.path == "/a" { Scene::Portrait } else { Scene::Vista }, W as usize, H as usize))
}
fn transition(kind: &str, n: i64, align: f32, v: Value) -> Transition {
    let s = schemas::transition(kind).unwrap();
    let mut t = Transition { kind: kind.into(), dur: f(n), align, ..Default::default() };
    for (k, x) in v.as_object().unwrap() {
        t.params.set_json(s, k, x, None).unwrap()
    }
    t
}
fn dip(n: i64, align: f32, c: [f32; 4]) -> Transition {
    transition("dip_to_color", n, align, json!({"color": c}))
}
/// What a colour is in an output: a solid picture of it in the same project.
fn solid(p: &Project, c: [f32; 4]) -> [f32; 3] {
    let mut p = p.clone();
    let mut g = Clip { id: p.new_id(), kind: ClipKind::Generator, generator: "solid".into(), dur: f(50), ..Default::default() };
    g.gen_params.set(schemas::generator("solid").unwrap(), "color", c, None).unwrap();
    let c = timeline(p, vec![g]).at(5).at(W as usize / 2, H as usize / 2);
    [c[0], c[1], c[2]]
}
/// Share of the colour at a place of a dip of `n` frames, and on which side of the colour that is.
fn share(x: f32, n: i64) -> (f32, bool) {
    let held = 1.0 / n as f32;
    let (out, back) = ((1.0 - held) * 0.5, (1.0 - held) * 0.5 + held);
    let soft = |x: f32| x * x * (3.0 - 2.0 * x);
    if x < out - 1e-5 {
        (soft(x / out), false)
    } else if x < back + 1e-5 {
        (1.0, x >= 0.5)
    } else {
        (1.0 - soft(((x - back) / (1.0 - back)).min(1.0)), true)
    }
}
/// Largest difference from what it should be.
fn off(got: &Pic, want: impl Fn(usize) -> [f32; 3]) -> f32 {
    let mut worst = 0.0f32;
    for (i, c) in got.px.iter().enumerate() {
        let w = want(i);
        (0..3).for_each(|k| worst = worst.max((c[k] - w[k]).abs()));
    }
    worst
}

/// Some frame is the colour and nothing else: even or odd lengths, wherever the cut lies, between clips or from and to nothing.
#[test]
fn the_middle_of_a_dip_is_its_colour() {
    let (mut bad, mut all) = (vec![], 0);
    for (output, c) in [("rec709", [0.0, 0.0, 0.0, 1.0]), ("rec709", [1.0, 1.0, 1.0, 1.0]), ("pq", [0.85, 0.2, 0.1, 1.0])] {
        let want = solid(&project(output), c);
        for n in [1i64, 2, 3, 4, 6, 12, 13, 24, 25] {
            let mut cases: Vec<(String, Film, i64)> = [("start", 0.0), ("center", 0.5), ("end", 1.0)]
                .into_iter()
                .map(|(place, align)| {
                    let film = Film::cut(project(output), CAMERAS, Some(dip(n, align, c)));
                    (format!("between clips, {place}"), film, CUT - (n as f64 * align as f64 + 1e-4) as i64)
                })
                .collect();
            cases.push(("from nothing".into(), Film::alone(project(output), dip(n, 0.5, c)), 0));
            cases.push(("to nothing".into(), Film::alone(project(output), dip(n, 0.5, c)), CUT - n));
            for (what, film, first) in cases {
                all += 1;
                let d = (0..n)
                    .map(|k| {
                        let p = film.clear(first + k);
                        off(&p, |_| want).max(p.px.iter().map(|c| 1.0 - c[3]).fold(0.0, f32::max))
                    })
                    .fold(f32::MAX, f32::min);
                if d > CODE {
                    bad.push(format!("{output} {c:?}, {n} frames {what}: {:.0} codes of 1023", d / CODE));
                }
            }
        }
    }
    assert!(bad.is_empty(), "the nearest frame is off in {} of {all} cases:\n{}", bad.len(), bad.join("\n"));
}
/// Any colour, in every output: on the way there and back the mix is the soft course, mirrored, and the clips lie beside it.
#[test]
fn a_dip_goes_through_its_colour() {
    let mut worst = 0.0f32;
    for output in OUTPUTS {
        let cut = Film::cut(project(output), CAMERAS, None);
        let (a, b) = (cut.at(10), cut.at(100));
        for c in [[0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0, 1.0], [0.85, 0.2, 0.1, 1.0], [0.1, 0.35, 0.9, 1.0]] {
            let want = solid(&project(output), c);
            for (n, align) in [(12i64, 0.5f32), (13, 0.0), (13, 1.0), (24, 0.5), (2, 0.5)] {
                let film = Film::cut(project(output), CAMERAS, Some(dip(n, align, c)));
                let first = CUT - (n as f32 * align) as i64;
                for k in 0..n {
                    let (w, late) = share((k as f32 + 0.5) / n as f32, n);
                    let side = if late { &b } else { &a };
                    let d = off(&film.at(first + k), |i| std::array::from_fn(|j| side.px[i][j] + (want[j] - side.px[i][j]) * w));
                    worst = worst.max(d);
                    assert!(d < 2.0 * CODE, "{output} {c:?}, frame {k} of {n} at {align}: {} codes (share of the colour {w})", d / CODE);
                }
                assert!(film.at(first - 1).px == a.px && film.at(first + n).px == b.px, "{output} {n} {align}");
            }
        }
    }
    println!("dip to colour: largest difference from its formula {:.2} of 1023", worst / CODE);
}
/// From nothing and to nothing: the colour comes over what lies below, covers it completely in the middle, and gives way to the picture.
#[test]
fn a_dip_from_and_to_nothing_covers_completely() {
    for output in ["rec709", "pq"] {
        for c in [[1.0, 1.0, 1.0, 1.0], [0.85, 0.2, 0.1, 1.0]] {
            let want = solid(&project(output), c);
            for n in [12i64, 13, 24, 2] {
                let film = Film::alone(project(output), dip(n, 0.5, c));
                let picture = film.at(30);
                for (tail, first) in [(false, 0), (true, CUT - n)] {
                    for k in 0..n {
                        let (w, late) = share((k as f32 + 0.5) / n as f32, n);
                        let side = |i: usize| if late != tail { picture.px[i] } else { [0.0; 4] };
                        let got = film.clear(first + k);
                        let d = off(&got, |i| std::array::from_fn(|j| side(i)[j] * (1.0 - w) + want[j] * w));
                        let cover = got.px.iter().enumerate().map(|(i, c)| (c[3] - (side(i)[3] * (1.0 - w) + w)).abs()).fold(0.0, f32::max);
                        assert!(
                            d < 2.5 * CODE && cover < 4e-3,
                            "{output} {c:?}, tail {tail}, frame {k} of {n}: {} codes, coverage {cover}",
                            d / CODE
                        );
                    }
                }
            }
        }
    }
}
/// Pictures that do not cover the whole frame (an upright clip, a title): in the middle the colour is complete wherever one of the two was or will
/// be; it comes and goes without a step, and where neither is, nothing comes.
#[test]
fn a_dip_of_narrow_pictures_is_complete_where_they_are() {
    let o = RenderOpts { transparent: true, ..opts(W, H) };
    // A 0..0.6, B 1.0..1.6 of the frame, in frame heights
    let narrow = |n: &Need| {
        let from = if n.path == "/a" { 0.0 } else { 1.0 };
        Some(frame_rgba(&Pic::from_fn(W as usize, H as usize, move |x, _, _, _| {
            if (from..from + 0.6).contains(&x) { [0.2, 0.6, 0.3, 1.0] } else { [0.0; 4] }
        })))
    };
    for (n, align) in [(12i64, 0.5f32), (13, 0.0)] {
        let film = Film::cut(project("rec709"), ["rec709", "rec709"], Some(dip(n, align, [1.0; 4])));
        let px = |p: &Pic, x: f32| p.at((x * H as f32) as usize, H as usize / 2);
        let mut full = 0;
        for k in 0..n {
            let p = render_at(&film.p, &film.s, f(CUT - (n as f32 * align) as i64 + k), &o, &narrow);
            let (w, late) = share((k as f32 + 0.5) / n as f32, n);
            let (a, b) = if late { (w, 1.0) } else { (1.0, w) };
            let (pa, pb) = (px(&p, 0.3), px(&p, 1.3));
            assert!((pa[3] - a).abs() < 4e-3 && (pb[3] - b).abs() < 4e-3, "frame {k} of {n}: {pa:?} {pb:?}, coverage {a} and {b}");
            assert!(px(&p, 0.8)[3] == 0.0, "frame {k} of {n}: something where neither is");
            full += [pa, pb].iter().all(|c| c.iter().all(|x| *x > 0.999)) as i32;
        }
        assert!((1..=2).contains(&full), "{n}: {full} frames of the colour");
    }
}
/// The white of the timeline is the white of what was chosen by hand  the rule of 2026-11-25): of dips, and of the
/// borders of wipes.
#[test]
fn the_white_of_the_timeline_is_the_white_of_dips_and_borders() {
    let mut bad = vec![];
    for output in ["pq", "hlg", "rec709"] {
        for paper in [100.0f32, 203.0, 300.0] {
            let mut p = project(output);
            p.color.paper_white = paper;
            for c in [[1.0, 1.0, 1.0, 1.0], [0.85, 0.2, 0.1, 1.0]] {
                let want = solid(&p, c);
                let dipped = Film::cut(p.clone(), CAMERAS, Some(dip(13, 0.0, c)));
                // the edge of a wipe of 13 frames from the cut on is in the middle in the seventh
                let wiped = transition("wipe", 13, 0.0, json!({"border": 400, "border_color": c}));
                let wiped = Film::cut(p.clone(), CAMERAS, Some(wiped));
                for (what, film) in [("dip", dipped), ("border", wiped)] {
                    let got = film.at(CUT + 6).at(W as usize / 2, H as usize / 2);
                    let d = (0..3).map(|k| (got[k] - want[k]).abs()).fold(0.0, f32::max);
                    if d > 1.5 * CODE {
                        bad.push(format!("{output}, reference white {paper}, {what} {c:?}: {got:?}, a solid picture is {want:?}"));
                    }
                }
            }
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}
