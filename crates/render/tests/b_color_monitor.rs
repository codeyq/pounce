//! cm-monitor-lut on the GPU: a picture that is drawn through a LUT is the picture of the codes that the LUT makes, in every view and comparison; what
//! measures the picture (false colours, zebras, warnings, focus) measures the picture; scopes that have one see those codes.
mod scopes_support;
use pn_color::Lut;
use pn_gpu::*;
use pn_media::Image;
use pn_render::scopes::Source;
use pn_render::viewer::*;
use pn_render::*;
use scopes_support::*;

const N: u32 = 64;
/// A LUT by its formula: what any reading of a cube gives exactly, red and blue exchanged, green turned round.
fn formula(c: [f32; 3]) -> [f32; 3] {
    [0.1 + 0.7 * c[2], 0.95 - 0.8 * c[1], 0.05 + 0.5 * c[0] + 0.25 * c[1]]
}
fn lut() -> MonitorLut {
    let mut l = Lut::identity(3);
    l.table.iter_mut().for_each(|v| *v = formula(*v));
    let (size, texels) = l.texels();
    MonitorLut(gpu().main.texture3d(size, &texels))
}
fn code(x: u32, y: u32) -> [f32; 3] {
    let h = |k: u32| ((x / 4 * 37 + y / 4 * 101 + k * 59 + 13).wrapping_mul(2_654_435_761) >> 20) as f32 / 4095.0;
    [h(0), h(1), h(2)]
}
fn picture(f: impl Fn([f32; 3]) -> [f32; 3], id: &str) -> Source {
    source(tex16(N, N, |x, y| f(code(x, y))), id)
}
fn params() -> ViewerParams {
    ViewerParams::new([0.0, 0.0, N as f32, N as f32], [0.0, 0.0, N as f32, N as f32])
}
fn draw(a: &Source, still: Option<&Source>, p: &ViewerParams) -> Image {
    let q = &gpu().main;
    let t = q.texture(N, N, fmt::RGBA16F);
    let mut cmd = q.cmd("viewer");
    cmd.render("clear", &[Target::clear(&t, [0.0; 4])], |_| {});
    Viewer::new().draw(&mut cmd, q, a, still, p, &t).unwrap();
    cmd.commit().wait().unwrap();
    read_image(q, &t, "display-p3").unwrap()
}
fn far(a: &Image, b: &Image) -> f32 {
    a.px.iter().zip(&b.px).flat_map(|(a, b)| (0..3).map(move |k| (a[k] - b[k]).abs())).fold(0.0, f32::max)
}
/// Where two pictures are not the same.
fn marks(a: &Image, b: &Image) -> Vec<bool> {
    a.px.iter().zip(&b.px).map(|(a, b)| (0..3).any(|k| (a[k] - b[k]).abs() > 2e-3)).collect()
}
#[test]
fn what_is_seen_is_the_picture_of_the_codes_of_the_lut() {
    for id in ["rec709-g24", "p3d65-g26", "pq"] {
        let (a, made, b) = (picture(|c| c, id), picture(formula, id), picture(|c| [c[1], c[0], 1.0 - c[2]], id));
        let of_b = picture(|c| formula([c[1], c[0], 1.0 - c[2]]), id);
        let with = |p: &ViewerParams| ViewerParams { lut: Some(lut()), ..p.clone() };
        let mut all = vec![("plain".to_string(), params())];
        for c in [Channel::Red, Channel::Green, Channel::Blue, Channel::Luma, Channel::Saturation] {
            all.push((format!("{c:?}"), ViewerParams { channel: c, ..params() }));
        }
        for (n, c) in [("wipe", Compare::Wipe { at: [0.4, 0.5], angle: 20.0, soft: 0.0 }), ("side", Compare::SideBySide), ("checker", Compare::Checker { cell: 8.0 }), ("difference", Compare::Difference { gain: 1.0 }), ("mix", Compare::Mix { amount: 0.3 })] {
            all.push((n.into(), ViewerParams { compare: c, ..params() }));
        }
        for (n, p) in &all {
            let got = draw(&a, Some(&b), &with(p));
            let want = draw(&made, Some(&of_b), p);
            // (side by side they are scaled, and what is scaled is the picture: edges of patches may be a little beside)
            assert!(far(&got, &want) < if n == "side" { if id == "pq" { 0.15 } else { 0.06 } } else if id == "pq" { 1e-2 } else { 2.5e-3 }, "{id} {n}: {}", far(&got, &want));
            if p.compare != (Compare::Difference { gain: 1.0 }) {
                assert!(far(&got, &draw(&a, Some(&b), p)) > 0.1, "{id} {n}: the LUT does something");
            }
        }
        // none: to the bit as it was
        assert_eq!(draw(&a, Some(&b), &params()).px, draw(&a, Some(&b), &ViewerParams { lut: None, ..params() }).px);
    }
}
/// What is drawn over a picture to measure it stands where it stands without the LUT.
#[test]
fn what_measures_the_picture_measures_the_picture() {
    let a = picture(|c| c, "rec709-g24");
    let lit = |p: ViewerParams| ViewerParams { lut: Some(lut()), ..p };
    let fc = ViewerParams { false_color: Some(FalseColor::Display), ..params() };
    assert!(far(&draw(&a, None, &fc), &draw(&a, None, &lit(fc.clone()))) < 1e-3, "false colours");
    let gamut = Some(pn_color::space("rec709-g24").gamut);
    for (n, p) in [
        ("zebra", ViewerParams { zebra: Zebra { high: Some(0.7), mid: None }, ..params() }),
        ("middle zebra", ViewerParams { zebra: Zebra { high: None, mid: Some([0.5, 0.05]) }, ..params() }),
        ("clipping", ViewerParams { warnings: Warnings { highlights: true, shadows: true, ..Default::default() }, ..params() }),
        ("gamut", ViewerParams { warnings: Warnings { gamut, ..Default::default() }, ..params() }),
        ("focus", ViewerParams { peaking: Some(Peaking { desaturate: false, ..Default::default() }), ..params() }),
    ] {
        let without = marks(&draw(&a, None, &params()), &draw(&a, None, &p));
        let with = marks(&draw(&a, None, &lit(params())), &draw(&a, None, &lit(p)));
        let (n0, differ) = (without.iter().filter(|m| **m).count(), without.iter().zip(&with).filter(|(a, b)| a != b).count());
        // (a mark that has the colour of the picture under it is seen in one of the two)
        assert!(differ * 50 <= n0.max(50), "{n}: {differ} of {n0} marks stand elsewhere");
    }
}
/// Scopes see the codes that the LUT makes.
#[test]
fn scopes_see_through_their_lut() {
    let (a, made) = (picture(|c| c, "rec709-g24"), picture(formula, "rec709-g24"));
    let q = &gpu().main;
    let mut cmd = q.cmd("lut");
    let seen = through(&mut cmd, q, &a, &lut().0).unwrap();
    cmd.commit().wait().unwrap();
    let i = read_image(q, &seen.tex, "rec709-g24").unwrap();
    for y in 0..N {
        for x in 0..N {
            let (got, c) = (i.px[(y * N + x) as usize], formula(code(x, y)));
            assert!((0..3).all(|k| (got[k] - c[k]).abs() < 1e-3), "{x} {y}: {got:?} {c:?}");
        }
    }
    let (s, w) = (scopes::measure(q, &seen, &Default::default()).unwrap(), scopes::measure(q, &made, &Default::default()).unwrap());
    let near = |a: &scopes::ChannelStats, b: &scopes::ChannelStats| (a.mean - b.mean).abs() < 1e-3 && (a.min - b.min).abs() < 2e-3 && (a.max - b.max).abs() < 2e-3;
    assert!(near(&s.r, &w.r) && near(&s.g, &w.g) && near(&s.b, &w.b));
}
