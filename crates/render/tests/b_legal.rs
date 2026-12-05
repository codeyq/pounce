//! color-broadcast-safe: a picture of every colour, also far outside of what an output holds, comes out inside of the legal range that is chosen (EBU R 103
//! Table 1); what was inside stays bit for bit; the GPU does what `pn_color::legal::limit` says; the viewers stripe what was brought inside, renders never.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;

/// A chart: greys and ramps from far below black to far above white, saturated colours of BT.2020 at every level, random colours.
fn chart() -> Vec<[f32; 4]> {
    let mut v = vec![];
    for i in 0..64 {
        let x = -0.4 + 1.8 * i as f32 / 63.0;
        v.push([x, x, x, 1.0]);
        v.push([x, 0.0, 0.0, 1.0]);
        v.push([0.0, x, x * 0.5, 1.0]);
        v.push([x * 1.3, x * 0.2, -x * 0.3, 1.0]);
    }
    let mut s = 11u64;
    while v.len() < 64 * 64 {
        s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let c = [s >> 40 & 1023, s >> 30 & 1023, s >> 20 & 1023].map(|x| x as f32 / 1023.0 * 1.6 - 0.3);
        v.push([c[0], c[1], c[2], 1.0])
    }
    v
}
/// Every pixel of the chart as the output has it.
fn rendered(source: &str, set: impl FnOnce(&mut ColorSettings), live: bool) -> (Vec<[f32; 4]>, bool) {
    let (w, h) = (64usize, 64usize);
    let mut s = Setup::space(w as u32, h as u32, source);
    set(&mut s.p.color);
    let (p, q) = s.build();
    let mut pic = Pic::new(w, h);
    pic.px = chart();
    let f = frame_rgba(&pic);
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, live, ..opts(w as u32, h as u32) });
    let ends = plan.ends.is_some();
    (render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0.px, ends)
}
const OUTPUTS: [(&str, bool); 4] = [("rec709-g24", false), ("rec2020", true), ("pq", true), ("hlg", true)];

#[test]
fn a_torture_chart_comes_out_legal_and_what_was_legal_stays() {
    for (out, bt2020) in OUTPUTS {
        for source in ["rec2020", "slog3-sgamut3cine"] {
            let free = rendered(source, |c| (c.output, c.peak_nits, c.drt) = (out.into(), if bt2020 { 1000.0 } else { 100.0 }, "none".into()), false).0;
            for range in ["nominal", "preferred"] {
                let r = pn_color::legal::range(range).unwrap();
                let (safe, ends) = rendered(source, |c| (c.output, c.peak_nits, c.drt, c.broadcast_safe) = (out.into(), if bt2020 { 1000.0 } else { 100.0 }, "none".into(), range.into()), false);
                assert!(ends);
                let k = pn_color::legal::luma(bt2020);
                let mut outside = 0;
                for (n, (a, b)) in free.iter().zip(&safe).enumerate() {
                    let v = [a[0] as f64, a[1] as f64, a[2] as f64];
                    assert!(b[..3].iter().all(|x| *x as f64 >= r[0] - 1e-6 && *x as f64 <= r[1] + 1e-6), "{out} {source} {range}: pixel {n} {a:?} is {b:?}");
                    if pn_color::legal::inside(v, r) {
                        assert_eq!(a.map(f32::to_bits), b.map(f32::to_bits), "{out} {source} {range}: pixel {n} was inside");
                    } else {
                        outside += 1;
                        let want = pn_color::legal::limit(v, k, r);
                        assert!((0..3).all(|c| (b[c] as f64 - want[c]).abs() < 2e-5), "{out} {source} {range}: pixel {n} {a:?}: GPU {b:?}, reference {want:?}");
                    }
                }
                // (a chart that is all inside proves nothing; the rendering of PQ and HLG keeps nearly all codes inside of 0 to 100 % by itself)
                assert!(outside > 400 || matches!(out, "pq" | "hlg"), "{out} {source} {range}: {outside} outside");
                println!("{out} {source} {range}: {outside} of {} outside", free.len());
            }
        }
    }
}

#[test]
fn the_viewers_stripe_what_was_brought_inside() {
    let set = |show: bool| move |c: &mut ColorSettings| (c.drt, c.broadcast_safe, c.broadcast_show) = ("none".into(), "nominal".into(), show);
    let quiet = rendered("rec2020", set(false), true).0;
    let render = rendered("rec2020", set(true), false).0;
    let viewer = rendered("rec2020", set(true), true).0;
    let free = rendered("rec2020", |c| c.drt = "none".into(), false).0;
    assert_eq!(quiet, render, "what is not asked for is not striped");
    let (mut striped, mut out) = (0, 0);
    for n in 0..free.len() {
        let v = [free[n][0] as f64, free[n][1] as f64, free[n][2] as f64];
        if pn_color::legal::inside(v, [0.0, 1.0]) {
            assert_eq!(viewer[n], render[n], "pixel {n} was inside");
        } else {
            out += 1;
            let (x, y) = (n % 64, n / 64);
            // centres of pixels: (x + 0.5 + y + 0.5) / 4
            let s = ((x + y + 1) / 4) & 3;
            match s {
                1 => assert_eq!(&viewer[n][..3], &[0.0; 3], "pixel {n}"),
                3 => assert_eq!(&viewer[n][..3], &[1.0; 3], "pixel {n}"),
                _ => assert_eq!(viewer[n], render[n], "pixel {n}"),
            }
            striped += (s & 1) as usize;
        }
    }
    assert!(striped > 100 && out > 2 * striped - 200, "{striped} of {out}");
}

#[test]
fn nothing_is_drawn_when_it_is_off() {
    let (_, ends) = rendered("rec709", |c| c.drt = "none".into(), false);
    assert!(!ends);
    let (_, ends) = rendered("rec709", |c| c.broadcast_show = true, true);
    assert!(!ends, "stripes without a range are nothing");
}

/// The codes of a movie end where the range that is chosen ends: those of the preferred one lie beyond black and white, of another picture in the same
/// place of memory they do not.
#[test]
fn codes_reach_as_far_as_the_range_says() {
    let f = {
        let mut pic = Pic::new(64, 64);
        pic.px = chart();
        frame_rgba(&pic)
    };
    let tex = gpu().main.texture(64, 64, fmt::RGBA16F);
    for (range, lo, hi) in [("preferred", 20, 984), ("", 64, 940), ("preferred", 20, 984), ("nominal", 64, 940)] {
        let mut s = Setup::space(64, 64, "rec709");
        (s.p.color.drt, s.p.color.broadcast_safe) = ("none".into(), range.into());
        let (p, q) = s.build();
        let plan = Plan::build(&p, &q, Time::ZERO, &opts(64, 64));
        let pb: pn_media::NewPixelBuffer = pn_media::PixelBuffer::new(64, 64, pn_gpu::fourcc(b"x444")).unwrap();
        let mut cmd = gpu().main.cmd("codes");
        Renderer::global().render(&mut cmd, &plan, &|_: &Need| Some(f.clone()), &tex, &gpu().main).unwrap();
        to_pixel_buffer(&mut cmd, &tex, &pb, 1, Levels::Video, 3).unwrap();
        cmd.commit().wait().unwrap();
        let (mut least, mut most) = (1023, 0);
        pb.freeze()
            .map_read(0, |d, bpr| {
                for i in 0..64 * 64 {
                    let o = i / 64 * bpr + i % 64 * 2;
                    let c = u16::from_le_bytes([d[o], d[o + 1]]) >> 6;
                    (least, most) = (c.min(least), c.max(most));
                }
            })
            .unwrap();
        assert!((least as i32 - lo).abs() <= 1 && (most as i32 - hi).abs() <= 1, "'{range}': {least} to {most}");
    }
}
/// A picture that is kept for who watches has its stripes, and a name of its own: no render takes it. Where nothing is striped it is the picture of everybody.
#[test]
fn what_is_striped_has_a_name_of_its_own() {
    let name = |show: bool, marks: bool| {
        let mut s = Setup::space(64, 64, "rec2020");
        (s.p.color.broadcast_safe, s.p.color.broadcast_show) = ("nominal".into(), show);
        let (p, q) = s.build();
        Plan::build(&p, &q, Time::ZERO, &RenderOpts { marks, ..opts(64, 64) }).identity().unwrap().key
    };
    assert_ne!(name(true, true), name(true, false), "a render would take a picture with stripes");
    assert_eq!(name(false, true), name(false, false));
}
