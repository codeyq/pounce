//! Interlaced material: every picture is one moment, in field order, as sharp as the motion allows.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: usize = 720;
const H: usize = 400;
/// Pictures at 50 per second; interlaced cameras soften them vertically so that single lines do not twitter.
type Moments = Vec<Pic>;
fn moments(n: usize, f: impl Fn(f32, f32, f32, usize) -> V3 + Sync) -> Moments {
    let px = 1.0 / H as f32;
    (0..n)
        .map(|k| {
            let p = Pic::from_fn(W, H, |x, y, _, _| {
                let c = f(x, y, px, k);
                [c[0], c[1], c[2], 1.0]
            });
            let at = |x: usize, y: i32| p.at(x, y.clamp(0, H as i32 - 1) as usize);
            let px = (0..W * H)
                .map(|i| {
                    let (x, y) = (i % W, (i / W) as i32);
                    std::array::from_fn(|c| (at(x, y - 1)[c] + 2.0 * at(x, y)[c] + at(x, y + 1)[c]) * 0.25)
                })
                .collect();
            Pic { w: W, h: H, px }
        })
        .collect()
}
/// Frames of 25 per second, two moments each.
fn weave(m: &Moments, top_first: bool) -> Vec<FrameRef> {
    (0..m.len() / 2)
        .map(|i| {
            let px = (0..W * H)
                .map(|k| {
                    let early = (k / W).is_multiple_of(2) == top_first;
                    m[2 * i + !early as usize].px[k]
                })
                .collect();
            frame_idx(&Pic { w: W, h: H, px }, i as i64)
        })
        .collect()
}
struct Rig {
    p: ProjectRef,
    s: SequenceRef,
    frames: Vec<FrameRef>,
}
impl Rig {
    fn new(frames: Vec<FrameRef>, top_first: bool, interlaced: bool, fps: i64, clip: Value) -> Rig {
        let mut s = Setup::new(W as u32, H as u32);
        let m = s.p.media.values_mut().next().unwrap();
        let v = &mut Arc::make_mut(m).info.video[0];
        (v.interlaced, v.top_field_first, v.rate) = (interlaced, top_first, FrameRate::new(25, 1));
        s.rate = FrameRate::new(fps as _, 1);
        for (k, x) in clip.as_object().unwrap() {
            match k.as_str() {
                "speed" => s.clip.speed = x.as_f64().unwrap(),
                "retime" => s.clip.retime = serde_json::from_value(x.clone()).unwrap(),
                _ => s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap(),
            }
        }
        let (p, s) = s.build();
        Rig { p, s, frames }
    }
    fn at(&self, f: i64, o: &RenderOpts) -> Pic {
        let last = self.frames.len() - 1;
        let pick = |n: &Need| Some(self.frames[((n.about().secs() * 25.0 + 1e-6).floor() as usize).min(last)].clone());
        render_at(&self.p, &self.s, self.s.rate.from_frame(f), o, &pick)
    }
}
fn o() -> RenderOpts {
    opts(W as u32, H as u32)
}
/// Field lines doubled linearly, and the two fields shown together.
fn bob(m: &Pic, keep: usize) -> Pic {
    let mut p = m.clone();
    for y in (0..H).filter(|y| y % 2 != keep) {
        for x in 0..W {
            let (a, b) = (if y > 0 { y - 1 } else { y + 1 }, if y + 1 < H { y + 1 } else { y - 1 });
            p.px[y * W + x] = std::array::from_fn(|c| (m.at(x, a)[c] + m.at(x, b)[c]) * 0.5)
        }
    }
    p
}
fn pan(x: f32, y: f32, px: f32, k: usize) -> V3 {
    portrait(x + k as f32 * 3.0 / H as f32, y, px)
}
fn still(x: f32, y: f32, px: f32, _: usize) -> V3 {
    portrait(x, y, px)
}
/// A turning bar and a falling disc in front of a still picture.
fn mixed(x: f32, y: f32, px: f32, k: usize) -> V3 {
    let t = k as f32;
    let mut c = vista(x, y, px);
    let (dx, dy) = (x - 0.5, y - 0.5);
    let a = t * 0.06;
    let (u, v) = (dx * a.cos() + dy * a.sin(), -dx * a.sin() + dy * a.cos());
    let bar = ((0.02 - v.abs()) / px + 0.5).clamp(0.0, 1.0) * ((0.3 - u.abs()) / px + 0.5).clamp(0.0, 1.0);
    c = mix3(c, [0.95, 0.9, 0.2], bar);
    let d = (0.08 - ((x - 1.3).powi(2) + (y - 0.1 - t * 0.012).powi(2)).sqrt()) / px + 0.5;
    mix3(c, [0.9, 0.15, 0.1], d.clamp(0.0, 1.0))
}
/// (ours, bob, weave) in dB for the fields 4..8.
fn score(m: &Moments, top_first: bool, opts: &RenderOpts) -> (f64, f64, f64) {
    let r = Rig::new(weave(m, top_first), top_first, true, 50, json!({}));
    let w = Rig::new(weave(m, top_first), top_first, false, 50, json!({}));
    let (mut a, mut b, mut c) = (0.0, 0.0, 0.0);
    for f in 4..8 {
        let keep = ((f % 2 == 0) != top_first) as usize;
        a += psnr(&r.at(f, opts), &m[f as usize]) / 4.0;
        b += psnr(&bob(&m[f as usize], keep), &m[f as usize]) / 4.0;
        c += psnr(&w.at(f, opts), &m[f as usize]) / 4.0;
    }
    (a, b, c)
}

#[test]
fn fifty_moments_a_second_in_order() {
    for top_first in [true, false] {
        let m = moments(16, mixed);
        let r = Rig::new(weave(&m, top_first), top_first, true, 50, json!({}));
        for f in 2..12usize {
            let p = r.at(f as i64, &o());
            let best = (0..16).max_by(|a, b| psnr(&p, &m[*a]).total_cmp(&psnr(&p, &m[*b]))).unwrap();
            assert_eq!(best, f, "top first {top_first}: picture {f} shows moment {best}");
        }
        // the lines of the field itself are untouched
        let p = r.at(6, &o());
        let keep = !top_first as usize;
        let d = (0..H)
            .filter(|y| y % 2 == keep)
            .flat_map(|y| (0..W).map(move |x| (x, y)))
            .map(|(x, y)| (p.at(x, y)[1] - m[6].at(x, y)[1]).abs())
            .fold(0.0, f32::max);
        assert!(d < 3e-3, "{d}");
    }
}
#[test]
fn a_timeline_at_half_the_rate_shows_first_fields() {
    let m = moments(16, mixed);
    let r = Rig::new(weave(&m, true), true, true, 25, json!({}));
    for f in 1..6 {
        let p = r.at(f, &o());
        let best = (0..16).max_by(|a, b| psnr(&p, &m[*a]).total_cmp(&psnr(&p, &m[*b]))).unwrap();
        assert_eq!(best as i64, 2 * f);
    }
}
#[test]
fn still_pictures_keep_every_line_and_moving_ones_show_no_combs() {
    let (s, m, p) = (moments(16, still), moments(16, mixed), moments(16, pan));
    for top_first in [true, false] {
        let (a, b, c) = score(&s, top_first, &o());
        println!("still {a:.1} dB, bob {b:.1}, weave {c:.1}");
        assert!(a > 45.0 && a > b + 8.0, "still: {a:.1} bob {b:.1}");
        let (a, b, c) = score(&m, top_first, &o());
        println!("mixed {a:.1} dB, bob {b:.1}, weave {c:.1}");
        assert!(a > b + 2.0 && a > c + 8.0, "mixed: {a:.1} bob {b:.1} weave {c:.1}");
        let (a, b, c) = score(&p, top_first, &o());
        println!("pan {a:.1} dB, bob {b:.1}, weave {c:.1}");
        assert!(a > b && a > c + 8.0, "pan: {a:.1} bob {b:.1} weave {c:.1}");
    }
    // noise must not be mistaken for motion
    let noisy: Moments = s
        .iter()
        .enumerate()
        .map(|(k, p)| Pic {
            w: W,
            h: H,
            px: p
                .px
                .iter()
                .enumerate()
                .map(|(i, c)| {
                    std::array::from_fn(|n| {
                        if n == 3 { 1.0 } else { c[n] + gauss((i % W) as i32, (i / W) as i32, k as u32 * 4 + n as u32) * 0.008 }
                    })
                })
                .collect(),
        })
        .collect();
    let r = Rig::new(weave(&noisy, true), true, true, 50, json!({}));
    let (a, b) = (psnr(&r.at(6, &o()), &s[6]), psnr(&bob(&noisy[6], 0), &s[6]));
    println!("noisy still {a:.1} dB, bob {b:.1}");
    assert!(a > b + 0.5, "noisy still: {a:.1} bob {b:.1}");
}
#[test]
fn ends_of_the_media_drafts_and_chroma() {
    let m = moments(16, mixed);
    let frames = weave(&m, true);
    let r = Rig::new(frames.clone(), true, true, 50, json!({}));
    for f in [0, 1, 14, 15] {
        let p = r.at(f, &o());
        assert!(psnr(&p, &m[f as usize]) > psnr(&bob(&m[f as usize], (f % 2) as usize), &m[f as usize]) - 0.5, "field {f}");
    }
    let draft = r.at(6, &RenderOpts { quality: Quality::Draft, ..o() });
    assert!(psnr(&draft, &m[6]) > 28.0, "{:.1}", psnr(&draft, &m[6]));
    // a draft asks for one frame only
    let plan = Plan::build(&r.p, &r.s, r.s.rate.from_frame(6), &RenderOpts { quality: Quality::Draft, ..o() });
    assert_eq!(plan.needs.len(), 1);
    assert_eq!(Plan::build(&r.p, &r.s, r.s.rate.from_frame(6), &o()).needs.len(), 3);
}
#[test]
fn slow_motion_works_on_fields() {
    let m = moments(16, pan);
    for (retime, want) in [("blend", 24.0), ("optical_flow", 30.0)] {
        let r = Rig::new(weave(&m, true), true, true, 50, json!({"speed": 0.5, "retime": retime}));
        // at half speed every second picture is a field, the others lie between two
        for f in [8i64, 10] {
            assert!(psnr(&r.at(f, &o()), &m[f as usize / 2]) > 33.0, "{retime} {f}: {:.1}", psnr(&r.at(f, &o()), &m[f as usize / 2]));
        }
        let half = moments(16, |x, y, px, k| portrait(x + (k as f32 + 0.5) * 3.0 / H as f32, y, px));
        let db = psnr(&r.at(9, &o()), &half[4]);
        println!("{retime}: {db:.1} dB");
        assert!(db > want, "{retime}: {db:.1}");
    }
}
#[test]
fn proxies_and_progressive_material_are_left_alone() {
    let m = moments(16, mixed);
    let r = Rig::new(weave(&m, true), true, true, 25, json!({}));
    let mut p = Project::clone(&r.p);
    let id = *p.media.keys().next().unwrap();
    p.media_mut(id).unwrap().proxy_path = "/proxy".into();
    let plan = Plan::build(&Arc::new(p), &r.s, Time::SECOND / 5, &RenderOpts { proxy: true, ..o() });
    let Item::Layer(l) = &plan.items[0] else { panic!() };
    assert!(l.woven.is_empty());
    let plan = Plan::build(&r.p, &r.s, Time::SECOND / 5, &o());
    let Item::Layer(l) = &plan.items[0] else { panic!() };
    assert_eq!((l.woven.len(), l.woven[0].later), (1, false));
}
#[test]
#[ignore = "contact sheet"]
fn sheet() {
    let m = moments(16, mixed);
    let r = Rig::new(weave(&m, true), true, true, 50, json!({}));
    let w = Rig::new(weave(&m, true), true, false, 50, json!({}));
    let mut s = Sheet::new(2, W, H);
    s.add_raw("woven", &w.at(6, &o()));
    s.add_raw("pounce", &r.at(6, &o()));
    s.add_raw("bob", &bob(&m[6], 0));
    s.add_raw("truth", &m[6]);
    println!("{}", s.save("fields").display());
}
#[test]
#[ignore = "performance: needs a quiet machine"]
fn hd_in_two_milliseconds() {
    let (w, h) = (1920u32, 1080u32);
    let pic = scene(Scene::Vista, w as usize, h as usize);
    let frames: Vec<FrameRef> = (0..4).map(|i| frame_idx(&pic, i)).collect();
    let time = |interlaced: bool| {
        let mut s = Setup::new(w, h);
        let v = &mut Arc::make_mut(s.p.media.values_mut().next().unwrap()).info.video[0];
        (v.interlaced, v.top_field_first, v.rate) = (interlaced, true, FrameRate::new(25, 1));
        s.rate = FrameRate::new(50, 1);
        let (p, q) = s.build();
        let plan = Plan::build(&p, &q, q.rate.from_frame(3), &RenderOpts::new(w, h));
        gpu_ms(&plan, &|n: &Need| Some(frames[(n.about().secs() * 25.0 + 1e-6) as usize].clone()), 20)
    };
    let (a, b) = (time(false), time(true));
    println!("progressive {a:.2} ms, deinterlaced {b:.2} ms");
    assert!(b - a < 2.0, "{:.2} ms", b - a);
}

/// The camcorder clip of the kit (1080i50, top field first) through the decoder.
#[test]
fn kit_camcorder_clip() {
    let path = std::path::Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/../../media/kit/HD/CLIP0002.MP4"));
    if !path.exists() {
        pn_base::skips::missing(&format!("{}", path.display()));
        return;
    }
    let src = pn_media::open_video(path, 0, Default::default()).unwrap();
    let info = pn_media::probe(path).unwrap();
    assert!(info.video[0].interlaced && info.video[0].top_field_first);
    let mut s = Setup::new(1920, 1080);
    Arc::make_mut(s.p.media.values_mut().next().unwrap()).info = info;
    s.rate = FrameRate::new(50, 1);
    let (p, q) = s.build();
    let mut plain = Project::clone(&p);
    let id = *plain.media.keys().next().unwrap();
    plain.media_mut(id).unwrap().info.video[0].interlaced = false;
    let plain = Arc::new(plain);
    let shot = |p: &ProjectRef, f: i64| {
        render_at(p, &q, q.rate.from_frame(f), &RenderOpts { exact: true, ..RenderOpts::new(1920, 1080) }, &|n: &Need| {
            src.get(src.frame_at(n.t) + n.step as i64).ok()
        })
    };
    // combing: lines differ more from their neighbours than from the lines two away
    let comb = |p: &Pic| {
        let (mut near, mut far) = (0f64, 0f64);
        for y in 2..p.h {
            for x in 0..p.w {
                let l = |y: usize| luma(p.at(x, y)) as f64;
                near += (l(y) - l(y - 1)).abs();
                far += (l(y) - l(y - 2)).abs()
            }
        }
        near / far
    };
    for f in [40, 41, 60, 61] {
        let (a, b) = (comb(&shot(&p, f)), comb(&shot(&plain, f)));
        println!("field {f}: combing {a:.2}, woven {b:.2}");
        assert!(a < 0.75 && a < b, "field {f}: {a:.2} woven {b:.2}");
    }
    let d = |a: i64, b: i64| mse(&shot(&p, a), &shot(&p, b)).sqrt();
    // fifty different moments: two steps of one field are about as large as one step of two
    let (one, two) = (d(60, 61) + d(61, 62), d(60, 62));
    assert!(d(60, 61) > two * 0.2 && d(61, 62) > two * 0.2 && one < two * 2.5, "{one} {two}");
}

// ------------------------------------------------------------------ what a person chooses
fn choose(r: &Rig, f: impl Fn(&mut pn_model::Decode)) -> ProjectRef {
    let mut p = (*r.p).clone();
    let id = *p.media.keys().next().unwrap();
    f(&mut p.media_mut(id).unwrap().decode);
    Arc::new(p)
}
fn shown(p: &ProjectRef, r: &Rig, frames: &[FrameRef], f: i64) -> Pic {
    let last = frames.len() - 1;
    let pick = |n: &Need| Some(frames[((n.about().secs() * 25.0 + 1e-6).floor() as usize).min(last)].clone());
    render_at(p, &r.s, r.s.rate.from_frame(f), &o(), &pick)
}
fn worst(a: &Pic, b: &Pic, at: impl Fn(usize) -> bool) -> f32 {
    (0..W * H).filter(|i| at(i / W)).flat_map(|i| (0..3).map(move |c| (a.px[i][c] - b.px[i][c]).abs())).fold(0.0, f32::max)
}
/// Off leaves the combs, blend shows both fields at once, linear makes a picture of one field and nothing else, adaptive keeps what stands still.
#[test]
fn every_method_is_what_it_says() {
    use pn_model::decode::Deinterlace::*;
    for top in [true, false] {
        let m = moments(12, pan);
        let frames = weave(&m, top);
        let r = Rig::new(frames.clone(), top, true, 50, json!({}));
        let woven = |f: i64| {
            let k = f as usize / 2;
            Pic { w: W, h: H, px: (0..W * H).map(|i| m[2 * k + ((i / W).is_multiple_of(2) != top) as usize].px[i]).collect() }
        };
        let p = choose(&r, |d| d.deinterlace = Off);
        for f in [4, 5] {
            assert!(worst(&shown(&p, &r, &frames, f), &woven(f), |_| true) < 0.004, "off: as it is woven, for both moments");
        }
        let p = choose(&r, |d| d.deinterlace = Blend);
        let w = woven(4);
        let both = Pic { w: W, h: H, px: (0..W * H).map(|i| { let y = i / W; let (u, d) = (if y == 0 { i + W } else { i - W }, if y == H - 1 { i - W } else { i + W }); std::array::from_fn(|c| w.px[i][c] * 0.5 + (w.px[u][c] + w.px[d][c]) * 0.25) }).collect() };
        for f in [4, 5] {
            assert!(worst(&shown(&p, &r, &frames, f), &both, |_| true) < 0.004, "blend: half of each field, for both moments");
        }
        // linear: the lines of the field are its own, the others come of it alone, whatever lies around
        let p = choose(&r, |d| d.deinterlace = Linear);
        let mut others = frames.clone();
        others.iter_mut().enumerate().filter(|x| x.0 != 2).for_each(|x| *x.1 = frames[5].clone());
        for f in [4i64, 5] {
            let a = shown(&p, &r, &frames, f);
            let parity = (f % 2 == 0) != top;
            assert!(worst(&a, &m[f as usize], |y| (y % 2 == 1) == parity) < 0.004, "linear: its own lines");
            assert!(worst(&a, &shown(&p, &r, &others, f), |_| true) < 1e-6, "linear: nothing of its neighbours");
            assert!(psnr(&a, &m[f as usize]) > psnr(&bob(&m[f as usize], (f % 2) as usize), &m[f as usize]) - 1.0);
            // the two moments are two pictures
            assert!(psnr(&a, &m[(f ^ 1) as usize]) < psnr(&a, &m[f as usize]) - 2.0, "linear: the moment of its field");
        }
        // adaptive keeps the lines of a still picture, linear cannot
        let s = moments(12, still);
        let frames = weave(&s, top);
        let r = Rig::new(frames.clone(), top, true, 50, json!({}));
        let (a, l) = (shown(&r.p, &r, &frames, 4), shown(&choose(&r, |d| d.deinterlace = Linear), &r, &frames, 4));
        assert!(psnr(&a, &s[4]) > psnr(&l, &s[4]) + 6.0, "{} {}", psnr(&a, &s[4]), psnr(&l, &s[4]));
        // progressive by word: nothing is done to it
        let p = choose(&r, |d| d.field_order = pn_model::decode::FieldOrder::Progressive);
        assert!(worst(&shown(&p, &r, &frames, 4), &s[4], |_| true) < 0.004);
    }
}
/// The order of the fields in place of what the file says: moments come one after the other.
#[test]
fn the_field_order_of_a_person_counts() {
    use pn_model::decode::FieldOrder::*;
    for top in [true, false] {
        let m = moments(12, pan);
        let frames = weave(&m, top);
        // the file says the other one, or nothing at all
        for (said, interlaced) in [(!top, true), (true, false)] {
            let r = Rig::new(frames.clone(), said, interlaced, 50, json!({}));
            let p = choose(&r, |d| d.field_order = if top { Top } else { Bottom });
            for f in 2..9i64 {
                let a = shown(&p, &r, &frames, f);
                let best = (0..12).max_by(|x, y| psnr(&a, &m[*x]).total_cmp(&psnr(&a, &m[*y]))).unwrap();
                assert_eq!(best as i64, f, "top first {top}, the file says {said} {interlaced}: picture {f} shows moment {best}");
            }
        }
    }
}
/// Film in the fields of 29.97 is film again: every picture whole, in its order, at 23.976, for every place where it may begin.
#[test]
fn pulldown_is_taken_out() {
    let film = moments(26, pan);
    let rate = FrameRate::new(30_000, 1001);
    for top in [true, false] {
        for number in 1..=10u8 {
            let x = pn_model::decode::Pulldown::of(number).unwrap();
            // the fields of a frame: which picture of film
            let of = |n: i64| {
                let (g, k) = ((n - x.phase as i64).div_euclid(5), (n - x.phase as i64).rem_euclid(5) as usize);
                let [a, b] = if x.advanced { [[0, 0], [1, 1], [1, 2], [2, 2], [3, 3]] } else { [[0, 0], [1, 1], [1, 2], [2, 3], [3, 3]] }[k];
                // (from the second group on, so that all are there)
                ((g * 4 + a + 4) as usize, (g * 4 + b + 4) as usize)
            };
            let frames: Vec<FrameRef> = (0..25)
                .map(|n| {
                    let (a, b) = of(n);
                    frame_idx(&Pic { w: W, h: H, px: (0..W * H).map(|i| film[if (i / W).is_multiple_of(2) == top { a } else { b }.min(25)].px[i]).collect() }, n)
                })
                .collect();
            let r = Rig::new(frames.clone(), top, true, 24, json!({}));
            let mut p = (*choose(&r, |d| d.pulldown = number)).clone();
            let id = *p.media.keys().next().unwrap();
            p.media_mut(id).unwrap().info.video[0].rate = rate;
            let p = Arc::new(p);
            let mut s = (*r.s).clone();
            s.rate = FrameRate::new(24_000, 1001);
            let s = Arc::new(s);
            let pick = |n: &Need| Some(frames[(rate.to_frame(n.about()) as usize).min(24)].clone());
            // (what the first picture is depends on where it begins)
            let first = x.at(Time::ZERO, rate).0;
            let start = of(first).0 as i64;
            let mut seen = vec![];
            for f in 2..14i64 {
                let a = render_at(&p, &s, s.rate.from_frame(f), &o(), &pick);
                let best = (0..26).max_by(|x, y| psnr(&a, &film[*x]).total_cmp(&psnr(&a, &film[*y]))).unwrap();
                assert!(worst(&a, &film[best], |_| true) < 0.004, "{x:?} top {top}: picture {f} is no whole one ({:.1} dB)", psnr(&a, &film[best]));
                seen.push(best as i64);
            }
            assert!(seen.windows(2).all(|w| w[1] == w[0] + 1), "{x:?} top {top}: {seen:?} from {start}");
            // without it there are combs
            let mut q = (*p).clone();
            q.media_mut(id).unwrap().decode = pn_model::Decode { field_order: pn_model::decode::FieldOrder::Progressive, ..Default::default() };
            let q = Arc::new(q);
            let whole = (2..14i64).filter(|f| { let a = render_at(&q, &s, s.rate.from_frame(*f), &o(), &pick); (0..26).any(|k| worst(&a, &film[k], |_| true) < 0.004) }).count();
            // (of the advanced kind the one frame of five that is mixed may be the one that is left out)
            assert!(x.advanced || whole < 12, "{whole}");
        }
    }
}
