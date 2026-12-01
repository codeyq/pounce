//! LUT files reach the picture exactly as they are written  A-12) and never vanish silently (A-13).
mod common;
use common::*;
use pn_base::*;
use pn_color::*;
use pn_gpu::gpu;
use pn_model::*;
use pn_render::*;
use std::path::PathBuf;
use std::sync::Arc;

const N: usize = 16;
const PX: u32 = 128;
/// 16×16 patches of 8×8 px whose neutral values run from −0.6 to 4.4, dense near black, with saturated ones between.
fn codes() -> Vec<[f32; 3]> {
    let half = |v: f32| half::f16::from_f32(v).to_f32();
    (0..N * N)
        .map(|i| {
            let t = i as f32 / 255.0;
            match i % 4 {
                0 => [t * t * 0.1; 3],
                1 => [t; 3],
                2 => [t * 5.0 - 0.6; 3],
                _ => [t * 2.0, 1.0 - t, (t * 7.0).fract() * 1.5],
            }
            .map(half)
        })
        .collect()
}
fn graded(g: Grade) -> (Vec<[f32; 3]>, RenderInfo) {
    let c = codes();
    let pic = Pic::from_fn(PX as usize, PX as usize, |_, _, x, y| {
        let v = c[y as usize / 8 * N + x as usize / 8];
        [v[0], v[1], v[2], 1.0]
    });
    let f = frame_rgba(&pic);
    let mut s = Setup::space(PX, PX, "rec709");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    s.clip.grade = Some(Arc::new(g));
    let (p, q) = s.build();
    let plan = Plan::build(&p, &q, Time::ZERO, &opts(PX, PX));
    let (pic, info) = render_info(&plan, &move |_: &Need| Some(f.clone()));
    ((0..N * N).map(|k| pic.at(k % N * 8 + 4, k / N * 8 + 4)).map(|v| [v[0], v[1], v[2]]).collect(), info)
}
fn chain(luts: &[String]) -> Grade {
    let nodes: Vec<Node> = luts
        .iter()
        .enumerate()
        .map(|(i, l)| Node { id: 10 + i as u64, inputs: vec![if i == 0 { 0 } else { 9 + i as u64 }], lut: l.clone(), ..Default::default() })
        .collect();
    Grade { output: 9 + nodes.len() as u64, nodes, ..Default::default() }
}
fn file(name: &str, l: &Lut) -> PathBuf {
    let d = std::env::temp_dir().join(format!("pn-luts-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    let p = d.join(name);
    std::fs::write(&p, l.to_cube()).unwrap();
    p
}
/// The LUTs the review measured, and the corners of the format.
fn odd() -> Vec<(&'static str, Lut)> {
    let gamma = |n: usize| (0..n).map(|i| [(i as f32 / (n - 1) as f32).powf(1.0 / 2.4); 3]).collect::<Vec<_>>();
    let log = |x: f32| ((x + 0.01).log2() - 0.01f32.log2()) / (16.01f32.log2() - 0.01f32.log2());
    let look = Lut::from_fn(33, "look", |v| [v[0].powf(0.8) * 0.9 + v[1] * 0.1, (v[1] * 1.1 - 0.02).max(0.0), v[2] * v[2]]);
    vec![
        ("cube.cube", look.clone()),
        ("gamma1d.cube", Lut { shaper: gamma(4096), ..Default::default() }),
        ("long1d.cube", Lut { shaper: gamma(65536), shaper_min: [-0.015; 3], shaper_max: [42.0; 3], ..Default::default() }),
        ("two1d.cube", Lut { shaper: vec![[0.1, 0.2, 0.3], [0.9, 0.8, 0.5]], ..Default::default() }),
        (
            "shaper.cube",
            Lut { shaper: (0..4096).map(|i| [log(i as f32 / 4095.0 * 16.0); 3]).collect(), shaper_max: [16.0; 3], ..look.clone() },
        ),
        ("wide.cube", Lut { min: [-0.5; 3], max: [2.0; 3], ..look.clone() }),
        ("channels.cube", Lut { min: [-0.5, 0.0, -0.1], max: [2.0, 1.5, 1.0], ..look }),
        ("small.cube", Lut { shaper: gamma(1024), ..Lut::identity(2) }),
    ]
}
#[test]
fn every_kind_of_lut_is_exact_in_the_picture() {
    let codes = codes();
    for (name, l) in odd() {
        let l = {
            let p = file(name, &l);
            let l = Lut::load(&p).unwrap();
            let (got, info) = graded(chain(&[p.to_string_lossy().into_owned()]));
            assert!(info.warnings.is_empty(), "{name}: {:?}", info.warnings);
            for (c, g) in codes.iter().zip(&got) {
                let w = l.sample(*c);
                for k in 0..3 {
                    // half floats of the composite, cut off
                    assert!((g[k] - w[k]).abs() < 4e-4 + w[k].abs() * 1e-3, "{name} {c:?}: {g:?} instead of {w:?}");
                }
            }
            l
        };
        // half way into the LUT
        let mut g = chain(&[file(name, &l).to_string_lossy().into_owned()]);
        g.nodes[0].lut_mix = 0.5;
        let (got, _) = graded(g);
        for (c, g) in codes.iter().zip(&got) {
            let w = l.sample(*c);
            for k in 0..3 {
                let w = 0.5 * (c[k] + w[k]);
                assert!((g[k] - w).abs() < 4e-4 + w.abs() * 1e-3, "{name} at 50 % {c:?}: {g:?} instead of {w}");
            }
        }
    }
}
#[test]
fn the_shader_is_the_reference_in_full_precision() {
    let src = format!(
        "{}\nkernel void t(texture3d<float> l [[texture(0)]], device const packed_float3* i [[buffer(0)]], device packed_float3* o [[buffer(1)]], uint p [[thread_position_in_grid]]) {{ o[p] = lut3(l, i[p]); }}",
        pn_color::MSL
    );
    let (q, g) = (&gpu().main, gpu());
    let k = g.compute_pipeline(&g.compile("lut.test", &src).unwrap(), "t", &[]).unwrap();
    let v: Vec<[f32; 3]> = (0..4096)
        .map(|i| {
            let r = |m: u32| ((i as u32).wrapping_mul(2654435761).wrapping_add(m.wrapping_mul(1640531527)) >> 8) as f32 / 16777216.0;
            [r(1) * 5.0 - 0.7, r(2) * 1.4 - 0.2, r(3) * r(3) * 0.05]
        })
        .collect();
    for (name, l) in odd() {
        let (size, texels) = l.texels();
        let (t, i, o) = (q.texture3d(size, &texels), q.buffer_with(&v), q.buffer(v.len() * 12));
        let mut cmd = q.cmd("t");
        cmd.compute("t", |e| {
            e.pipeline(&k);
            e.tex(0, &t);
            e.buf(0, &i);
            e.buf(1, &o);
            e.dispatch(v.len(), 1);
        });
        cmd.commit().wait().unwrap();
        let mut worst = 0f32;
        for (x, got) in v.iter().zip(o.read::<[f32; 3]>(0, v.len())) {
            let w = l.sample(*x);
            for c in 0..3 {
                worst = worst.max((got[c] - w[c]).abs());
            }
        }
        // a 65536 entry table resolves about 2e-3 of a step in single precision
        assert!(worst < if name == "long1d.cube" { 2e-4 } else { 4e-5 }, "{name}: {worst}");
    }
}
#[test]
fn unusable_luts_are_reported() {
    let looks: Vec<String> = looks::LOOKS.iter().take(grade::MAX_LUTS + 1).map(|l| format!("builtin:{}", l.id)).collect();
    // a file that is not there
    let (got, info) = graded(chain(&["/no/such.cube".into()]));
    assert!(info.warnings.len() == 1 && info.warnings[0].contains("/no/such.cube"), "{:?}", info.warnings);
    assert!(codes().iter().zip(&got).all(|(a, b)| (0..3).all(|c| (a[c] - b[c]).abs() < 1e-2)), "the picture stays as it is");
    // a damaged one
    let p = std::env::temp_dir().join(format!("pn-luts-bad-{}.cube", std::process::id()));
    std::fs::write(&p, "LUT_3D_SIZE 3\n0 0 0\n").unwrap();
    let (_, info) = graded(chain(&[p.to_string_lossy().into_owned()]));
    assert!(info.warnings.len() == 1 && info.warnings[0].contains("truncated"), "{:?}", info.warnings);
    std::fs::remove_file(&p).unwrap();
    // as many different LUTs as fit, and one more
    let (_, info) = graded(chain(&looks[..grade::MAX_LUTS]));
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    let (_, info) = graded(chain(&looks));
    let last = &looks[grade::MAX_LUTS];
    assert!(info.warnings.len() == 1 && info.warnings[0].contains(last.as_str()), "{:?}", info.warnings);
    // the same LUT in many nodes is one
    let (_, info) = graded(chain(&vec![looks[0].clone(); 20]));
    assert!(info.warnings.is_empty(), "{:?}", info.warnings);
    let c = grade::compile(&chain(&vec![looks[0].clone(); 20]), Time::ZERO, space("rec709"), 1.0, luts::LutStore::global());
    assert_eq!((c.luts.len(), c.nodes.len()), (1, 20));
}

/// A LUT file that goes away is not used as it was; a render that holds what was read ends with what it began with.
#[test]
fn a_lut_that_went_away_is_kept_for_a_render_alone() {
    use pn_render::luts::LutStore;
    let p = file("away.cube", &Lut::identity(5));
    let id = p.to_string_lossy().into_owned();
    let s = LutStore::global();
    s.lut(&id).unwrap();
    std::fs::remove_file(&p).unwrap();
    let held = s.hold();
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(s.lut(&id).is_ok(), "the render goes on");
    drop(held);
    std::thread::sleep(std::time::Duration::from_millis(1100));
    assert!(s.lut(&id).is_err(), "it is gone");
}
