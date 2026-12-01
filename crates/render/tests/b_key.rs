//! The chroma key (fx-chroma-key) on a composite that is made here, in linear light, with the alpha and the colours it is made of.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

const W: u32 = 960;
const H: u32 = 540;
fn run(f: &FrameRef, v: Value, output: &str) -> Pic {
    let mut s = Setup::new(W, H);
    s.p.color.output = output.into();
    s.clip.fx = vec![effect("chroma_key", v)];
    let (p, q) = s.build();
    let g = f.clone();
    render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, ..opts(W, H) }, &move |_: &Need| Some(g.clone()))
}
fn lin(v: f32) -> f64 {
    (v.max(0.0) as f64).powf(2.4)
}
fn code(v: f64) -> f32 {
    v.max(0.0).powf(1.0 / 2.4) as f32
}
const SCREEN: [f32; 3] = [0.12, 0.70, 0.24];
const SKIN: [f32; 3] = [0.80, 0.60, 0.50];
const COLOURS: [[f32; 3]; 5] = [SKIN, [0.5, 0.5, 0.5], [0.85, 0.85, 0.85], [0.62, 0.20, 0.18], [0.20, 0.25, 0.60]];
/// Discs of the colours (radius 70, edge of `soft` px) in a row, a half-covered strip above them.
fn truth(x: f64, y: f64, soft: f64) -> (f64, usize) {
    for k in 0..5 {
        let d = (x - 110.0 - 185.0 * k as f64).hypot(y - 330.0) - 70.0;
        if d < soft {
            return ((0.5 - d / soft).clamp(0.0, 1.0), k);
        }
    }
    if y > 60.0 && y < 160.0 && x > 60.0 && x < 900.0 {
        // a veil: 20 to 80 %
        return (0.2 + 0.6 * ((x - 60.0) / 840.0), 1);
    }
    (0.0, 1)
}
/// The screen is lit unevenly: 15 % less light at the sides.
fn light(x: f64) -> f64 {
    1.0 - 0.15 * ((x / W as f64 - 0.5) * 2.0).powi(2)
}
fn composite(soft: f64, spill: f64) -> FrameRef {
    frame_rgba(&Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
        let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
        let (a, k) = truth(x, y, soft);
        let l = light(x);
        std::array::from_fn(|c| {
            if c == 3 {
                return 1.0;
            }
            let s = lin(SCREEN[c]) * l;
            // light of the screen on what stands before it
            let f = lin(COLOURS[k][c]) + spill * s;
            code(f * a + s * (1.0 - a))
        })
    }))
}
/// Mean difference of the matte, over all of it and where it is neither 0 nor 1.
fn errors(p: &Pic, soft: f64) -> (f64, f64) {
    let (mut all, mut edge, mut n) = (0.0, 0.0, 0.0);
    for j in 0..H as usize {
        for i in 0..W as usize {
            let (a, _) = truth(i as f64 + 0.5, j as f64 + 0.5, soft);
            let d = (p.at(i, j)[3] as f64 - a).abs();
            all += d;
            if a > 0.02 && a < 0.98 {
                (edge, n) = (edge + d, n + 1.0)
            }
        }
    }
    (all / (W * H) as f64, edge / n)
}
#[test]
fn the_matte_is_the_alpha_it_was_made_with() {
    for soft in [2.0, 10.0] {
        let f = composite(soft, 0.0);
        for output in ["rec709", "pq", "hlg"] {
            let p = run(&f, json!({}), output);
            let (all, edge) = errors(&p, soft);
            println!("edges of {soft} px, {output}: {all:.4} off in the mean, {edge:.4} where it is in between");
            assert!(all <= 0.02, "{soft} {output}: {all}");
            // clean where there is screen, solid where there is none
            for j in (0..H as usize).step_by(3) {
                for i in (0..W as usize).step_by(3) {
                    let (a, _) = truth(i as f64 + 0.5, j as f64 + 0.5, soft);
                    let m = p.at(i, j)[3];
                    assert!((a > 0.0 || m < 0.02) && (a < 1.0 || m > 0.98), "{soft} {output} at {i},{j}: {m} of {a}");
                }
            }
        }
    }
    // whatever was picked of the screen: lighter or darker by a third of its light
    for k in [0.75, 1.3] {
        let c = SCREEN.map(|v| code(lin(v) * k));
        let (all, _) = errors(&run(&composite(4.0, 0.0), json!({"color": [c[0], c[1], c[2], 1]}), "rec709"), 4.0);
        assert!(all <= 0.02, "picked at {k}: {all}");
    }
}
#[test]
fn nothing_of_the_screen_stays_on_skin() {
    let mid = |p: &Pic, k: usize| {
        let c = p.crop(110 + 185 * k - 30, 300, 60, 60);
        let n = c.px.len() as f64;
        [0, 1, 2, 3].map(|i| c.px.iter().map(|v| v[i] as f64).sum::<f64>() / n)
    };
    // without spill: skin is what it was, not a trace of green, not a trace of what would replace it
    let p = run(&composite(4.0, 0.0), json!({}), "rec709");
    let s = mid(&p, 0);
    assert!((0..3).all(|c| (s[c] / s[3] - SKIN[c] as f64).abs() < 0.015), "{s:?}");
    // with the light of the screen on it: seven tenths of it at least are gone, whichever colour
    for spill in [0.06, 0.12] {
        let f = composite(4.0, spill);
        let before = mid(&run(&f, json!({"despill": 0}), "rec709"), 0);
        let p = run(&f, json!({"despill": 100}), "rec709");
        let s = mid(&p, 0);
        println!("spill {spill}: green {:.3} -> {:.3} of {:.3}", before[1] / before[3], s[1] / s[3], SKIN[1]);
        assert!(before[1] / before[3] > SKIN[1] as f64 + 0.008 && s[1] / s[3] < SKIN[1] as f64 + 0.3 * (before[1] / before[3] - SKIN[1] as f64).max(0.02), "{before:?} {s:?}");
        // neutral stays neutral: no green beyond red and blue
        for k in [1, 2] {
            let g = mid(&p, k);
            assert!((g[1] - g[0].max(g[2])) / g[3] < 0.01, "{k}: {g:?}");
        }
        // half of it takes away a part
        let half = mid(&run(&f, json!({"despill": 30}), "rec709"), 0);
        assert!(half[1] / half[3] < before[1] / before[3] - 0.002 && half[1] / half[3] > s[1] / s[3] + 0.002, "{half:?}");
    }
    // edges have no seam of the screen's colour: what is left of a pixel is the colour it was made of
    let p = run(&composite(10.0, 0.0), json!({}), "rec709");
    let (mut sum, mut n) = (0.0, 0.0);
    for j in 250..410 {
        for i in 30..190 {
            let (a, k) = truth(i as f64 + 0.5, j as f64 + 0.5, 10.0);
            let c = p.at(i, j);
            if k == 0 && a > 0.3 && a < 0.9 {
                sum += ((c[1] - c[0]) / c[3]) as f64 - (SKIN[1] - SKIN[0]) as f64;
                n += 1.0
            }
        }
    }
    assert!((sum / n).abs() < 0.03, "{}", sum / n);
}
#[test]
fn the_matte_is_shaped_by_its_settings() {
    let f = composite(10.0, 0.0);
    let base = run(&f, json!({"despill": 0}), "rec709");
    // density: what is below the lower limit is nothing, what is above the upper one is solid, in between it is stretched
    for (lo, hi) in [(0.2, 1.0), (0.0, 0.7), (0.15, 0.85)] {
        let p = run(&f, json!({"despill": 0, "clip_black": lo, "clip_white": hi}), "rec709");
        let worst = p.px.iter().zip(&base.px).map(|(a, b)| (a[3] as f64 - ((b[3] as f64 - lo) / (hi - lo)).clamp(0.0, 1.0)).abs()).fold(0.0, f64::max);
        assert!(worst < 0.01, "{lo} {hi}: {worst}");
    }
    // the edge moves by the pixels it is told (at 1080 lines)
    let f = composite(2.0, 0.0);
    let wide = |p: &Pic| p.crop(20, 330, 180, 1).px.iter().map(|c| c[3] as f64).sum::<f64>();
    for s in [-8.0, -4.0, 4.0, 8.0] {
        let d = wide(&run(&f, json!({"shrink": s}), "rec709")) - wide(&run(&f, json!({}), "rec709"));
        println!("edge by {s}: {d:.2} px wider");
        // (two edges, half a pixel each for one at 1080 lines; a positive one shrinks)
        assert!((d + s * 0.5 * 2.0).abs() < 0.13 * f64::abs(s) + 0.2, "{s}: {d}");
    }
    // softened: as much matte as before, less steep
    let soft = run(&f, json!({"blur": 20}), "rec709");
    let steep = |p: &Pic| (20..200).map(|x| (p.at(x + 1, 330)[3] - p.at(x, 330)[3]).abs()).fold(0.0f32, f32::max);
    assert!((wide(&soft) - wide(&run(&f, json!({}), "rec709"))).abs() < 1.5 && steep(&soft) < 0.75 * steep(&run(&f, json!({}), "rec709")), "{} {}", steep(&soft), steep(&run(&f, json!({}), "rec709")));
}
/// A shadow on the screen stays as a veil of black of its own darkness; without that it goes with the screen.
#[test]
fn shadows_on_the_screen_are_kept() {
    for dark in [0.4, 0.6, 0.8] {
        let f = frame_rgba(&Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
            let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
            let disc = (x - 300.0).hypot(y - 270.0) < 90.0;
            // a shadow with a soft edge
            let d = ((x - 600.0) / 1.6).hypot(y - 330.0) - 70.0;
            let k = 1.0 - (1.0 - dark) * (0.5 - d / 60.0).clamp(0.0, 1.0);
            std::array::from_fn(|c| if c == 3 { 1.0 } else if disc { COLOURS[1][c] } else { code(lin(SCREEN[c]) * k) })
        }));
        let (kept, gone) = (run(&f, json!({"shadows": 100}), "rec709"), run(&f, json!({}), "rec709"));
        let at = |p: &Pic, x: usize, y: usize| p.at(x, y);
        assert!(at(&gone, 600, 330)[3] < 0.02, "{dark}: {:?}", at(&gone, 600, 330));
        let v = at(&kept, 600, 330);
        assert!((v[3] as f64 - (1.0 - dark)).abs() < 0.07 && v[0].max(v[1]).max(v[2]) < 0.02, "{dark}: {v:?}");
        // nothing where there is no shadow, all of it where it stands
        assert!(at(&kept, 850, 80)[3] < 0.02 && at(&kept, 300, 270)[3] > 0.98);
        let half = run(&f, json!({"shadows": 50}), "rec709");
        assert!((at(&half, 600, 330)[3] - v[3] * 0.5).abs() < 0.02);
    }
}
/// A shape behind the key cuts off what is no screen (a garbage mask), in SDR and HDR; an outline of the key keeps a thing of the colour of the screen (a
/// hold-out mask), with its spill.
#[test]
fn a_garbage_mask_cuts_off_and_a_hold_out_keeps() {
    use pn_model::vector::{VShape, ellipse};
    let f = frame_rgba(&Pic::from_fn(W as usize, H as usize, |_, _, i, j| {
        let (x, y) = (i as f64 + 0.5, j as f64 + 0.5);
        // a stand of lights beside the screen, a person, and a leaf in the colour of the screen
        if x > 760.0 {
            [0.3, 0.3, 0.32, 1.0]
        } else if (x - 480.0).hypot(y - 300.0) < 80.0 {
            [SKIN[0], SKIN[1], SKIN[2], 1.0]
        } else {
            [SCREEN[0], SCREEN[1], SCREEN[2], 1.0]
        }
    }));
    for output in ["rec709", "pq", "hlg"] {
        let shot = |fx: Vec<Effect>| {
            let mut s = Setup::new(W, H);
            s.p.color.output = output.into();
            s.clip.fx = fx;
            let (p, q) = s.build();
            let g = f.clone();
            render_at(&p, &q, Time::ZERO, &RenderOpts { transparent: true, ..opts(W, H) }, &move |_: &Need| Some(g.clone()))
        };
        let bare = shot(vec![]);
        let mut key = effect("chroma_key", json!({}));
        let alone = shot(vec![key.clone()]);
        assert!(alone.at(900, 270)[3] > 0.99 && alone.at(200, 270)[3] < 0.01 && alone.at(480, 300)[3] > 0.99, "{output}: without masks");
        key.masks = vec![std::sync::Arc::new(VShape { invert: true, ..VShape::new(1, ellipse([0.25, 0.5], [0.05, 0.1])) })];
        let garbage = effect("shape_mask", json!({"shape": "rectangle", "center": [0.42, 0.5], "size": [0.41, 0.48], "feather": 0}));
        let p = shot(vec![key, garbage]);
        // in the middle of the leaf: as it was, green and all; beside it the key
        let (a, b) = (p.at(240, 270), bare.at(240, 270));
        assert!((0..4).all(|k| (a[k] - b[k]).abs() < 2e-3), "{output}: held out {a:?} of {b:?}");
        assert!(p.at(340, 270)[3] < 0.01 && p.at(480, 300)[3] > 0.99, "{output}: keyed beside it");
        assert!((820..W as usize).step_by(7).all(|x| p.at(x, 270)[3] < 1e-3), "{output}: cut off");
        // cut off at the edge of the shape: 0.42 + 0.41 of the width
        assert!((100..440).step_by(9).all(|y| p.at(793, y)[3] > 0.99 && p.at(800, y)[3] < 1e-3), "{output}: {:?} {:?}", p.at(793, 200), p.at(800, 200));
    }
}
