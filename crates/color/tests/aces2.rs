//! The output transform of ACES 2.0 against what OpenColorIO 2.5.0, run as a black box, makes of the same colours (aces2.txt, tools/qa/aces_reference.py:
//! no code of Pounce, and nothing read of its), and against itself.
use pn_color::aces2::Aces2;
use pn_color::{Drt, DrtParams, Gamut, space};

fn limit(s: &str) -> Gamut {
    match s {
        "rec709" => Gamut::Rec709,
        "p3" => Gamut::P3D65,
        _ => Gamut::Rec2020,
    }
}
#[test]
fn every_output_is_that_of_the_reference() {
    let (mut p, mut name, mut seen, mut worst) = (None, "", 0, 0f64);
    for l in include_str!("aces2.txt").lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w[0] {
            "#" => {}
            "out" => {
                let peak: f64 = w[2].parse().unwrap();
                p = Some(DrtParams::new(Drt::Aces2, Gamut::Ap1, space(w[1]), peak).limited(Some(limit(w[3]))));
                name = l;
            }
            _ => {
                let v: Vec<f64> = w.iter().map(|x| x.parse().unwrap()).collect();
                let p: &DrtParams = p.as_ref().unwrap();
                let got = p.apply([v[0], v[1], v[2]]);
                // (light of the display: a code of a gamma near black says little, and the numbers of the reference are of 32 bits)
                let light = |c: [f64; 3]| c.map(|x| p.out.tf.decode(x));
                let (a, b) = (light(got), light([v[3], v[4], v[5]]));
                let top = b[0].max(b[1]).max(b[2]);
                let dark = p.out.tf == pn_color::Transfer::Hlg && v[3..].iter().all(|x| *x < 0.04);
                for c in 0..3 {
                    let e = (got[c] - v[3 + c]).abs().min((a[c] - b[c]).abs() / top.max(1e-9));
                    worst = worst.max(if e < 5e-5 { e } else { 0.0 });
                    // a twentieth of a code of ten bits, about what 32 bits of the black box leave (it takes no light under 1e-4 of the peak through the system gamma of HLG)
                    assert!(e < 5e-5 || (dark && e < 3e-3), "{name}: {:?} is {got:?}, not {:?}", &v[..3], &v[3..]);
                }
                seen += 1
            }
        }
    }
    assert!(seen == 720, "{seen}");
    println!("worst: {worst:.1e} of {seen}");
}
/// Neutrals are those of the tone scale, and stay neutral, whatever the peak.
#[test]
fn neutrals_are_the_tone_scale() {
    for (peak, want) in [(100.0, 9.999933), (500.0, 13.192876), (1000.0, 14.511552), (4000.0, 16.824208)] {
        let a = Aces2::of(peak, Gamut::Rec709);
        let v = a.forward([0.18; 3], 1.0).map(|x| x * 100.0);
        assert!(v.iter().all(|x| (x - want).abs() < 1e-5), "{peak}: {v:?}");
        for x in [0.001, 0.05, 1.0, 20.0] {
            let v = a.forward([x; 3], 1.0);
            assert!((v[0] / v[1] - 1.0).abs() < 1e-9 && (v[2] / v[1] - 1.0).abs() < 1e-9, "{v:?}");
            assert!((v[1] * 100.0 / pn_color::Tonescale::new(peak).fwd(x) - 1.0).abs() < 1e-9);
        }
    }
}
/// What a display shows goes back to the light that becomes it: every colour of it, not the neutrals alone.
#[test]
fn the_inverse_shows_every_colour_again() {
    for (peak, g) in [(100.0, Gamut::Rec709), (100.0, Gamut::P3D65), (1000.0, Gamut::Rec2020), (1000.0, Gamut::P3D65), (4000.0, Gamut::P3D65)] {
        let a = Aces2::of(peak, g);
        let (mut worst, mut beyond) = (0f64, 0);
        for i in 0..17 * 17 * 17 {
            let c = [i % 17, i / 17 % 17, i / 289].map(|k| (k as f64 / 16.0).powf(2.4) * peak / 100.0);
            let light = a.inverse(c, 1.0);
            // (what AP1 does not hold no light of it becomes)
            if light.iter().any(|x| !(-1e-9..a.brightest).contains(x)) {
                beyond += 1;
                continue;
            }
            let b = a.forward(light, 1.0);
            let code = |x: f64| (x.max(0.0) * 100.0 / peak).powf(1.0 / 2.4);
            worst = worst.max((0..3).map(|k| (code(b[k]) - code(c[k])).abs()).fold(0.0, f64::max));
        }
        println!("{peak} {g:?}: worst {worst:.1e}, {beyond} of 4913 outside of AP1");
        assert!(worst < 1e-4 && beyond < 4913 / 20, "{peak} {g:?}: {worst}, {beyond}");
    }
}
/// A contrast turns the light about grey before the tone scale, and the inverse knows it.
#[test]
fn contrast_turns_about_grey() {
    let a = Aces2::of(100.0, Gamut::Rec709);
    let (soft, hard) = (a.forward([0.05; 3], 0.8), a.forward([0.05; 3], 1.3));
    assert!((a.forward([0.18; 3], 1.3)[1] - a.forward([0.18; 3], 1.0)[1]).abs() < 1e-12);
    assert!(soft[1] > a.forward([0.05; 3], 1.0)[1] && hard[1] < a.forward([0.05; 3], 1.0)[1]);
    let c = [0.3, 0.12, 0.06];
    let b = a.inverse(a.forward(c, 1.3), 1.3);
    assert!((0..3).all(|i| (b[i] / c[i] - 1.0).abs() < 1e-6), "{b:?}");
}
/// The inputs: codes of cameras in ACES2065-1 (the same black box, its built-in transforms).
#[test]
fn inputs_are_those_of_the_reference() {
    let (mut of, mut seen) = ("", 0);
    let mut far = vec![];
    for l in include_str!("aces_inputs.txt").lines() {
        let w: Vec<&str> = l.split_whitespace().collect();
        match w[0] {
            "#" => {}
            "in" => of = w[1],
            _ => {
                let v: Vec<f64> = w.iter().map(|x| x.parse().unwrap()).collect();
                let got = space(of).convert(space("aces2065-1"), [v[0], v[1], v[2]]);
                let top = v[3..].iter().fold(0.0f64, |a, x| a.max(x.abs()));
                for c in 0..3 {
                    let e = (got[c] - v[3 + c]).abs() / top;
                    if e > 5e-4 { far.push(format!("{of}: {:?} is {got:?}, not {:?}", &v[..3], &v[3..])) }
                }
                seen += 1
            }
        }
    }
    assert!(seen == 84 && far.is_empty(), "{seen}: {far:#?}");
}
