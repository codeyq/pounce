//! Very bright light of a colour that lies outside of the gamut (a LUT of S-Log3 was 16 ΔE2000 off at codes above 0.80): what the GPU
//! renders of it is what the reference of the rendering (`pn_color::drt`, f64) makes of the same light, with the camera's shoulder (S-Log3) and without
//! (DaVinci Intermediate); and the reference turns no colour into white within a step of light that nothing can see (the tone of each channel takes
//! the light of the brightest at most up to `pn_color::drt::PER_CHANNEL_LIGHT`, smoothly).
mod common;
use common::*;
use pn_base::*;
use pn_color::*;
use pn_gpu::{fmt, gpu};
use pn_render::*;

/// What the GPU makes of light of DaVinci Wide Gamut, given as codes of `media`, through `drt` to BT.709 at gamma 2.4.
fn gpu_of(drt: &str, light: &[[f64; 3]], media: &str, code: &dyn Fn([f64; 3]) -> [f64; 3]) -> Vec<[f64; 3]> {
    let (w, h) = (128usize, light.len().div_ceil(16) * 8);
    let mut s = Setup::space(w as u32, h as u32, media);
    (s.p.color.output, s.p.color.drt) = ("rec709-g24".into(), drt.into());
    let (p, q) = s.build();
    let mut pic = Pic::new(w, h);
    for y in 0..h {
        for x in 0..w {
            if let Some(l) = light.get(y / 8 * 16 + x / 8) {
                let c = code(*l).map(|v| v as f32);
                pic.px[y * w + x] = [c[0], c[1], c[2], 1.0]
            }
        }
    }
    let f = frame_rgba(&pic);
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(w as u32, h as u32) });
    let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0;
    (0..light.len()).map(|k| i.px[(k / 16 * 8 + 4) * w + k % 16 * 8 + 4]).map(|c| [c[0] as f64, c[1] as f64, c[2] as f64]).collect()
}
fn di(l: f64) -> f64 {
    if l > 0.00262409 { ((l + 0.0075).log2() + 7.0) * 0.07329248 } else { l * 10.44426855 }
}
/// Magentas and others with a channel below zero light (what S-Log3 and D-Log codes below black give beside bright ones), from a stop under grey to
/// about 500 times as bright, in DaVinci Wide Gamut.
fn lights() -> Vec<[f64; 3]> {
    let m = Gamut::Rec709.to(Gamut::DavinciWide);
    let mut v = vec![];
    for c in [[1.0, -0.48, 0.59], [1.0, -0.2, 0.9], [0.6, -0.3, 1.0], [1.0, 0.9, -0.3], [-0.2, 1.0, 0.7]] {
        for e in 0..48 {
            let k = 0.09 * (2f64).powf(e as f64 / 4.0);
            v.push(m.apply(c.map(|x| x * k)))
        }
    }
    v
}
/// The GPU renders such light as the reference does, to a thousandth of display code (pounce and pounce2, with the shoulder of S-Log3 and without one).
#[test]
fn bright_light_outside_of_the_gamut_is_rendered_as_its_reference() {
    let light = lights();
    let out = space("rec709-g24");
    let to_cam = Gamut::DavinciWide.to(Gamut::SGamut3Cine);
    let slog = |l: [f64; 3]| to_cam.apply(l).map(|v| Transfer::SLog3.encode(v));
    // (the frame holds half floats: the reference is given the light of the codes as the GPU reads them)
    let half = |c: [f64; 3]| c.map(|v| half::f16::from_f64(v).to_f64());
    let from_slog = |l: [f64; 3]| Gamut::SGamut3Cine.to(Gamut::DavinciWide).apply(half(slog(l)).map(|v| Transfer::SLog3.decode(v)));
    let undi = |c: f64| if c > 0.02740668 { (2f64).powf(c / 0.07329248 - 7.0) - 0.0075 } else { c / 10.44426855 };
    let from_di = |l: [f64; 3]| half(l.map(di)).map(undi);
    let mut bad = vec![];
    for (name, drt) in [("pounce", Drt::Pounce), ("pounce2", Drt::Pounce2)] {
        for (media, clip) in [("davinci-intermediate", None), ("slog3-sgamut3cine", Some(Transfer::SLog3.sensor_clip().unwrap()))] {
            let g = if clip.is_some() { gpu_of(name, &light, media, &slog) } else { gpu_of(name, &light, media, &|l| l.map(di)) };
            let p = DrtParams::new(drt, Gamut::DavinciWide, out, 100.0).clip(clip);
            let mut worst = (0.0f64, [0.0; 3], [0.0; 3], [0.0; 3]);
            for (l, g) in light.iter().zip(&g) {
                let read = if clip.is_some() { from_slog(*l) } else { from_di(*l) };
                let c = p.render(read).map(|v| v.max(0.0).powf(1.0 / 2.4));
                let d = (0..3).map(|k| (g[k] - c[k]).abs()).fold(0.0, f64::max);
                if d > worst.0 {
                    worst = (d, *l, *g, c)
                }
            }
            println!("{name} {media}: worst {:.5} at {:.2?}: gpu {:.4?} reference {:.4?}", worst.0, worst.1, worst.2, worst.3);
            if worst.0 > 1e-3 {
                bad.push(format!("{name} {media}: {:.4} at {:.2?}: gpu {:.4?} reference {:.4?}", worst.0, worst.1, worst.2, worst.3))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// Light of any brightness: a node keeps codes up to far beyond every camera (a strong saturation or exposure of a bright red), and the brightest of them is
/// white or the palest of its hue on the GPU as in the reference, never grey. (The power 6 of the light that the tone of each channel takes left the range of
/// a float from 10⁹ on, and the light became none: such a red was 81 % grey.)
#[test]
fn light_beyond_every_camera_is_rendered_as_its_reference() {
    let m = Gamut::Rec709.to(Gamut::DavinciWide);
    let mut light = vec![];
    for c in [[1.0, 0.3, 0.1], [1.0, -0.2, 0.9], [0.1, 0.9, 0.5], [0.2, 0.1, 1.0], [1.0, 1.0, 1.0]] {
        light.extend((2..=14).map(|e| m.apply(c.map(|x: f64| x * 10f64.powi(e)))))
    }
    let out = space("rec709-g24");
    let undi = |c: f64| if c > 0.02740668 { (2f64).powf(c / 0.07329248 - 7.0) - 0.0075 } else { c / 10.44426855 };
    let mut bad = vec![];
    for (name, drt) in [("pounce", Drt::Pounce), ("pounce2", Drt::Pounce2)] {
        let g = gpu_of(name, &light, "davinci-intermediate", &|l| l.map(di));
        let p = DrtParams::new(drt, Gamut::DavinciWide, out, 100.0);
        for (l, g) in light.iter().zip(&g) {
            let read = l.map(di).map(|v| half::f16::from_f64(v).to_f64()).map(undi);
            let c = p.render(read).map(|v| v.max(0.0).powf(1.0 / 2.4));
            if (0..3).any(|k| (g[k] - c[k]).abs() > 2e-3) {
                bad.push(format!("{name} at {:.1e} {:.1e} {:.1e}: gpu {g:.4?} reference {c:.4?}", l[0], l[1], l[2]))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What the judge's grade makes of S-Log3 magentas beyond the clip of the camera (red 1.56 to 1.58 and blue 1.46 of DaVinci Intermediate, green at
/// the lowest code a node keeps): along a hundredth of a stop of red the reference goes from a light pink to white. A rendering has no step that
/// one hundredth of a stop makes (cm-drt: "no creases").
#[test]
fn bright_light_outside_of_the_gamut_has_no_step() {
    let dec = |c: f64| if c > 0.02740668 { (2f64).powf(c / 0.07329248 - 7.0) - 0.0075 } else { c / 10.44426855 };
    let out = space("rec709-g24");
    let mut bad = vec![];
    for (name, drt) in [("pounce", Drt::Pounce), ("pounce2", Drt::Pounce2)] {
        let p = DrtParams::new(drt, Gamut::DavinciWide, out, 100.0).clip(Transfer::SLog3.sensor_clip());
        let at = |r: f64| p.render([dec(r), dec(-4.0), dec(1.4609)]).map(|v| v.max(0.0).powf(1.0 / 2.4));
        let mut worst = (0.0f64, 0.0);
        for i in 0..400 {
            let r = 1.55 + 0.0001 * i as f64;
            let (a, b) = (at(r), at(r + 0.0001));
            let d = (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f64::max);
            if d > worst.0 {
                worst = (d, r)
            }
        }
        println!("{name}: the largest step of display code for 0.0001 of DI code (0.002 stops): {:.4} at red {:.4}", worst.0, worst.1);
        if worst.0 > 0.005 {
            bad.push(format!("{name}: {:.4} at red {:.4} of DI code", worst.0, worst.1))
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
