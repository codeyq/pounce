//! The criterion of cm-hdr-hlg in pictures (by QA): the OETF and the OOTF of BT.2100 at points, as they come out of the renderer.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::{fmt, gpu};
use pn_model::*;
use pn_render::*;

type C = [f64; 3];
const A: f64 = 0.178_832_77;
fn pq(nits: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let y = (nits / 10_000.0f64).max(0.0).powf(m1);
    ((c1 + c2 * y) / (1.0 + c3 * y)).powf(m2)
}
fn pq_nits(code: f64) -> f64 {
    let (m1, m2, c1, c2, c3) = (2610.0 / 16384.0, 2523.0 / 4096.0 * 128.0, 3424.0 / 4096.0, 2413.0 / 4096.0 * 32.0, 2392.0 / 4096.0 * 32.0);
    let p = code.max(0.0).powf(1.0 / m2);
    10_000.0 * ((p - c1).max(0.0) / (c2 - c3 * p)).powf(1.0 / m1)
}
fn hlg_code(e: f64) -> f64 {
    let (b, c) = (1.0 - 4.0 * A, 0.5 - A * (4.0 * A).ln());
    if e <= 1.0 / 12.0 { (3.0 * e.max(0.0)).sqrt() } else { A * (12.0 * e - b).ln() + c }
}
/// Nits on a display of this peak, to the signal of BT.2100 (inverse OOTF, OETF).
fn signal(nits: C, peak: f64) -> C {
    let g = 1.2 + 0.42 * (peak / 1000.0).log10();
    let y = (0.2627 * nits[0] + 0.6780 * nits[1] + 0.0593 * nits[2]) / peak;
    nits.map(|n| hlg_code(n / peak * y.max(1e-12).powf((1.0 - g) / g)))
}
fn through(src: &str, out: &str, peak: f32, v: C) -> C {
    let mut s = Setup::space(16, 16, src);
    (s.p.color.output, s.p.color.peak_nits) = (out.into(), peak);
    let (p, q) = s.build();
    let f = frame_rgba(&Pic::flat(16, 16, [v[0] as f32, v[1] as f32, v[2] as f32, 1.0]));
    let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..opts(16, 16) });
    let i = render_image_in(&gpu().main, &plan, &move |_: &Need| Some(f.clone()), fmt::RGBA32F).unwrap().0;
    let c = i.px[8 * 16 + 8];
    [c[0] as f64, c[1] as f64, c[2] as f64]
}
#[test]
fn points_of_bt_2100_in_the_picture() {
    let half = |v: f64| half::f16::from_f64(v).to_f64();
    let (mut worst, mut at) = (0.0f64, String::new());
    let mut rows = vec![];
    for peak in [400.0f32, 600.0, 1000.0, 2000.0] {
        for c in [[0.5, 0.5, 0.5], [1.0, 1.0, 1.0], [10.0, 10.0, 10.0], [50.0, 50.0, 50.0], [100.0, 100.0, 100.0], [203.0, 203.0, 203.0], [80.0, 20.0, 5.0], [5.0, 60.0, 10.0], [10.0, 15.0, 70.0]] {
            let code = c.map(|n| half(pq(n)));
            let got = through("pq", "hlg", peak, code);
            let want = signal(code.map(pq_nits), peak as f64);
            let d = (0..3).map(|k| (got[k] - want[k]).abs()).fold(0.0, f64::max);
            rows.push(format!("{peak} {c:?}: {d:.6} {got:?} {want:?}"));
            if d > worst {
                (worst, at) = (d, format!("{peak} {c:?}: {got:?} for {want:?}"));
            }
        }
    }
    eprintln!("{}\nworst {worst:.6} at {at}", rows.join("\n"));
    // as the codes of a file of 10 bits can tell it, and the criterion
    assert!(worst < 1e-3, "{worst}: {at}");
    assert!(worst < 1e-4, "{worst}: {at}");
}
