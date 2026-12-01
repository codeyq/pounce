//! Light of every kind of source on every kind of display: reference white, HLG and PQ from one timeline, clipped highlights, tone zones, and the
//! codes that reach an encoder.
mod common;
use common::*;
use pn_base::*;
use pn_color::*;
use pn_gpu::{NewPixelBuffer, PixelBuffer, fmt, fourcc, gpu};
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

fn sp(id: &str) -> ColorSpace {
    find_space(id).unwrap().space
}
/// The centre of a flat picture of code value `v` in `src`, rendered to `out`.
fn through(src: &str, out: &str, v: [f64; 3], edit: impl Fn(&mut Project, &mut Clip)) -> [f64; 3] {
    let mut s = Setup::space(32, 32, src);
    s.p.color.output = out.into();
    s.p.color.peak_nits = if is_hdr(sp(out)) { 1000.0 } else { 100.0 };
    edit(&mut s.p, &mut s.clip);
    let (p, q) = s.build();
    let f = frame_rgba(&Pic::flat(32, 32, [v[0] as f32, v[1] as f32, v[2] as f32, 1.0]));
    let (pic, info) = render_info(&Plan::build(&p, &q, Time::ZERO, &opts(32, 32)), &move |_: &Need| Some(f.clone()));
    assert!(info.complete && info.warnings.is_empty(), "{:?}", info.warnings);
    let c = pic.at(16, 16);
    [c[0], c[1], c[2]].map(|x| x as f64)
}
/// Code values of an HDR output as nits on a display of `peak`.
fn nits(out: &str, v: [f64; 3], peak: f64) -> [f64; 3] {
    let s = sp(out);
    match s.tf {
        Transfer::Pq => v.map(pq_to_nits),
        _ => {
            let (e, l) = (v.map(hlg_inv_oetf), s.gamut.luma());
            let y = e[0] * l[0] + e[1] * l[1] + e[2] * l[2];
            e.map(|x| x * peak * y.max(1e-9).powf(hlg_gamma(peak) - 1.0))
        }
    }
}
fn close(a: [f64; 3], b: [f64; 3], rel: f64, what: &str) {
    for c in 0..3 {
        assert!((a[c] - b[c]).abs() <= rel * b[c].abs().max(2.0), "{what}: {a:?} against {b:?}");
    }
}
fn grade(nodes: &[Value]) -> Arc<Grade> {
    let mut g = Grade::default();
    for (i, v) in nodes.iter().enumerate() {
        let mut n = Node { id: 900 + i as Id, inputs: vec![g.output], ..Default::default() };
        for (k, x) in v.as_object().unwrap() {
            n.params.set_json(schemas::node(), k, x, None).unwrap()
        }
        g.output = n.id;
        g.nodes.push(n);
    }
    Arc::new(g)
}
const COLOURS: [[f64; 3]; 8] = [
    [0.4, 0.4, 0.4],
    [0.15, 0.15, 0.15],
    [0.75, 0.75, 0.75],
    [1.0, 1.0, 1.0],
    [0.75, 0.0, 0.0],
    [0.0, 0.75, 0.0],
    [0.0, 0.0, 0.75],
    [0.75, 0.45, 0.3],
];

/// P-4: pictures made for an SDR display have the same light in PQ and HLG masters, graded or not, through a LUT or a generator.
#[test]
fn sdr_pictures_have_the_same_light_in_pq_and_hlg() {
    let lut = std::env::temp_dir().join(format!("pounce-hdr-{}.cube", std::process::id()));
    std::fs::write(&lut, "LUT_3D_SIZE 2\n0 0 0\n1 0 0\n0 1 0\n1 1 0\n0 0 1\n1 0 1\n0 1 1\n1 1 1\n").unwrap();
    let path = lut.to_string_lossy().into_owned();
    for kind in ["plain", "graded", "lut", "generator"] {
        for c in COLOURS {
            let edit = |p: &mut Project, k: &mut Clip| {
                let _ = p;
                match kind {
                    "graded" => k.grade = Some(grade(&[json!({"exposure": 0.0005})])),
                    "lut" => {
                        let pipeline =
                            ColorPipeline { mode: PipelineMode::Lut, lut: path.clone(), lut_input: "native".into(), ..Default::default() };
                        k.grade = Some(Arc::new(Grade { pipeline, ..Default::default() }))
                    }
                    "generator" => {
                        k.kind = ClipKind::Generator;
                        k.generator = "solid".into();
                        // its colours are sRGB swatches
                        let v = c.map(|x| Transfer::Srgb.encode(Transfer::Gamma24.decode(x)));
                        k.gen_params.set_json(schemas::generator("solid").unwrap(), "color", &json!([v[0], v[1], v[2], 1]), None).unwrap()
                    }
                    _ => {}
                }
            };
            let of = |out: &str| nits(out, through("rec709", out, c, edit), 1000.0);
            let want = Gamut::Rec709.to(Gamut::Rec2020).apply(c.map(|x| Transfer::Gamma24.decode(x))).map(|x| x * 203.0);
            let tol = if kind == "generator" { 0.02 } else { 0.012 };
            close(of("pq"), want, tol, &format!("{kind} {c:?} pq"));
            close(of("hlg"), want, tol, &format!("{kind} {c:?} hlg"));
        }
    }
    let _ = std::fs::remove_file(lut);
}
/// A-18, P-7: reference white moves SDR pictures, graphics and the diffuse white of scene light alike; PQ and HLG video keep their own light.
#[test]
fn reference_white_moves_everything_without_nits_of_its_own() {
    for paper in [100.0f32, 203.0, 300.0] {
        for out in ["pq", "hlg"] {
            let set = |p: &mut Project, _: &mut Clip| p.color.paper_white = paper;
            let w = nits(out, through("rec709", out, [1.0; 3], set), 1000.0);
            close(w, [paper as f64; 3], 0.01, &format!("SDR white, {out}"));
            for log in ["slog3-sgamut3cine", "nlog", "dlog-dgamut", "dlogm", "applelog", "acescg"] {
                let s = sp(log);
                let w = nits(out, through(log, out, [s.tf.encode(1.0); 3], set), 1000.0);
                close(w, [paper as f64; 3], 0.012, &format!("{log} diffuse white, {out}"));
            }
            let grey = nits(out, through("nlog", out, [Transfer::NLog.encode(0.18); 3], set), 1000.0)[1];
            assert!((grey / paper as f64 - 26.0 / 203.0).abs() < 0.006, "{out} {paper}: grey {grey}");
            // video with nits of its own
            let pq = nits(out, through("pq", out, [nits_to_pq(150.0); 3], set), 1000.0);
            close(pq, [150.0; 3], 0.01, &format!("PQ video, {out}"));
            let hlg = nits(out, through("hlg", out, [0.75; 3], set), 1000.0);
            close(hlg, [203.0; 3], 0.01, &format!("HLG video, {out}"));
        }
    }
}
/// P-7: HLG cameras look the same in HLG and PQ masters, graded or not, and stand beside log material.
#[test]
fn hlg_video_is_the_same_on_hlg_and_pq() {
    for v in
        [[0.2, 0.2, 0.2], [0.38, 0.38, 0.38], [0.6, 0.45, 0.35], [0.75, 0.75, 0.75], [0.9, 0.7, 0.2], [0.3, 0.4, 0.95], [1.0, 1.0, 1.0]]
    {
        for nodes in [false, true] {
            let edit = |_: &mut Project, k: &mut Clip| {
                if nodes {
                    k.grade = Some(grade(&[json!({"exposure": 0.0005})]))
                }
            };
            let h = through("hlg", "hlg", v, edit);
            if !nodes {
                (0..3).for_each(|c| assert!((h[c] - v[c]).abs() < 6e-4, "{v:?} {h:?}"));
            }
            let (a, b) = (nits("hlg", h, 1000.0), nits("pq", through("hlg", "pq", v, edit), 1000.0));
            close(b, a, 0.015, &format!("{v:?} nodes {nodes}"));
        }
    }
    // a stop of exposure is a stop of light in both
    let up = |_: &mut Project, k: &mut Clip| k.grade = Some(grade(&[json!({"exposure": 1})]));
    let (a, b) = (through("hlg", "hlg", [0.4; 3], up), through("hlg", "pq", [0.4; 3], up));
    close(nits("pq", b, 1000.0), nits("hlg", a, 1000.0), 0.015, "a stop up");
    // a smaller display: the highlights alone give way (BT.2408 annex 5)
    let small = |p: &mut Project, _: &mut Clip| p.color.peak_nits = 600.0;
    let white = through("hlg", "pq", [1.0; 3], small).map(pq_to_nits)[1];
    let half = through("hlg", "pq", [0.5; 3], small).map(pq_to_nits)[1];
    assert!((white - 600.0).abs() < 8.0, "{white}");
    assert!((half - hlg_light([hlg_inv_oetf(0.5) / HLG_WHITE; 3], Gamut::Rec2020.luma())[1]).abs() < 0.8, "{half}");
    // the same scene in N-Log and HLG
    for x in [0.05, 0.18, 0.5, 0.9] {
        let (a, b) = (
            through("nlog", "pq", [Transfer::NLog.encode(x); 3], |_, _| {}),
            through("hlg", "pq", [Transfer::Hlg.encode(x); 3], |_, _| {}),
        );
        let (a, b) = (pq_to_nits(a[1]), pq_to_nits(b[1]));
        assert!((a / b - 1.0).abs() < if x < 0.1 { 0.08 } else { 0.03 }, "scene {x}: {a} nits from N-Log, {b} from HLG");
    }
}
/// PQ video in an HLG master: the light stays, what the display cannot show is cut at its peak.
#[test]
fn pq_video_keeps_its_light_in_hlg() {
    for v in [[26.0, 26.0, 26.0], [203.0, 203.0, 203.0], [400.0, 120.0, 60.0], [30.0, 60.0, 300.0], [950.0, 950.0, 950.0]] {
        let h = nits("hlg", through("pq", "hlg", v.map(nits_to_pq), |_, _| {}), 1000.0);
        close(h, v, 0.015, &format!("{v:?}"));
    }
}
/// P-5: an HDR picture of an SDR project is made for 1000 nits unless a peak is given.
#[test]
fn hdr_peak_is_never_an_sdr_default() {
    let s = Setup::space(32, 32, "nlog");
    let (p, q) = s.build();
    let plan = |out: Option<&str>, peak: Option<f32>| {
        Plan::build(&p, &q, Time::ZERO, &RenderOpts { output: out.map(Into::into), peak_nits: peak, ..opts(32, 32) }).peak
    };
    assert_eq!(
        (plan(None, None), plan(Some("pq"), None), plan(Some("hlg"), None), plan(Some("display-p3"), None)),
        (100.0, 1000.0, 1000.0, 100.0)
    );
    assert_eq!(plan(Some("pq"), Some(600.0)), 600.0);
    let mut s = Setup::space(32, 32, "nlog");
    (s.p.color.output, s.p.color.peak_nits) = ("pq".into(), 4000.0);
    let (p, q) = s.build();
    let plan = |out: Option<&str>| Plan::build(&p, &q, Time::ZERO, &RenderOpts { output: out.map(Into::into), ..opts(32, 32) }).peak;
    assert_eq!((plan(None), plan(Some("hlg")), plan(Some("rec709"))), (4000.0, 4000.0, 100.0));
}
/// P-10: what a sensor cannot see beyond is display white in SDR; below diffuse white cameras match as before.
#[test]
fn clipped_light_is_white() {
    for id in ["slog3-sgamut3cine", "nlog", "dlog-dgamut", "dlogm", "applelog", "hlg"] {
        let tf = sp(id).tf;
        let clip = tf.sensor_clip().unwrap();
        for out in ["rec709", "display-p3"] {
            let w = through(id, out, [tf.encode(clip); 3], |_, _| {});
            assert!(w.iter().all(|x| *x > 0.998), "{id} {out}: {w:?}");
            // exposure of the media moves the clipping point with the light
            let w = through(id, out, [tf.encode(clip); 3], |p, _| p.media.values_mut().for_each(|m| Arc::make_mut(m).exposure = -1.0));
            // (a stop less of a camera that has not two above white cannot be brought to white without a knee: it stays a light grey)
            assert!(w.iter().all(|x| *x > if clip > 7.0 { 0.998 } else { 0.85 }), "{id} {out} at -1 stop: {w:?}");
        }
        let grey = through(id, "rec709", [tf.encode(0.18); 3], |_, _| {});
        assert!((grey[1] - 0.40).abs() < 0.004, "{id}: {grey:?}");
        let white = through(id, "rec709", [tf.encode(0.9); 3], |_, _| {});
        let want = DrtParams::new(Drt::Pounce, Gamut::Rec709, sp("rec709"), 100.0).apply([0.9; 3]);
        assert!((white[1] - want[1]).abs() < if clip > 5.0 { 0.002 } else { 0.007 }, "{id}: {white:?} {want:?}");
    }
    // the reference rendering of ACES knows no camera
    let aces = through("dlogm", "rec709", [Transfer::DLogM.encode(3.7); 3], |p, _| p.color.drt = "aces".into());
    assert!((aces[1] - Transfer::Gamma24.encode(Tonescale::new(100.0).fwd(3.7) / 100.0)).abs() < 0.003, "{aces:?}");
}
/// A neutral log ramp of `lo..hi` stops, 512 wide.
fn ramp(lo: f64, hi: f64) -> Pic {
    Pic::from_fn(512, 8, |_, _, x, _| {
        let v = Transfer::DavinciIntermediate.encode(0.18 * (lo + (hi - lo) * x as f64 / 511.0).exp2()) as f32;
        [v, v, v, 1.0]
    })
}
fn ramp_through(nodes: &[Value], out: &str) -> Vec<f32> {
    let mut s = Setup::space(512, 8, "davinci-intermediate");
    s.p.color.output = out.into();
    s.p.color.peak_nits = if out == "pq" { 1000.0 } else { 100.0 };
    if !nodes.is_empty() {
        s.clip.grade = Some(grade(nodes))
    }
    let (p, q) = s.build();
    let f = frame_rgba(&ramp(-10.0, 8.0));
    let pic = render_plan(&Plan::build(&p, &q, Time::ZERO, &opts(512, 8)), &move |_: &Need| Some(f.clone()));
    (0..512).map(|x| pic.at(x, 4)[1]).collect()
}
fn reversal(r: &[f32]) -> f32 {
    let (mut top, mut worst) = (f32::MIN, 0f32);
    for v in r {
        top = top.max(*v);
        worst = worst.max(top - v);
    }
    worst
}
/// P-1: no zone, no combination and no log wheel turns a tone scale around; neutral zones change nothing.
#[test]
fn tone_zones_never_reverse() {
    let z = |k: f64| json!([0, 0, k, 1]);
    let plain = ramp_through(&[], "rec709");
    let neutral = ramp_through(&[json!({"hdr_high": z(0.0), "exposure": 1e-6})], "rec709");
    for (a, b) in plain.iter().zip(&neutral) {
        assert!((a - b).abs() < 1.5e-3, "{a} {b}");
    }
    let mut graded = 0;
    for out in ["rec709", "pq"] {
        for zone in ["hdr_black", "hdr_dark", "hdr_shadow", "hdr_light", "hdr_high", "hdr_spec"] {
            for k in [-8.0, -3.0, -2.0, -1.5, -0.5, 0.5, 1.5, 2.0, 8.0] {
                let r = ramp_through(&[json!({zone: z(k)})], out);
                assert!(reversal(&r) < 1.1e-3, "{zone} {k} {out}: {} codes", reversal(&r) * 1023.0);
                graded += r.iter().zip(&plain).any(|(a, b)| (a - b).abs() > 0.02) as u32;
            }
        }
        for all in [
            json!({"hdr_high": z(-2.0), "hdr_spec": z(-2.5), "highlights": -100, "shadows": 100, "hdr_shadow": z(2.0), "hdr_dark": z(2.0)}),
            json!({"hdr_light": z(-3.0), "hdr_high": z(-3.0), "hdr_shadow": z(3.0), "hdr_black": z(3.0)}),
            json!({"hdr_ranges": [0, 0, 0, 0.05], "hdr_ranges2": [0, 0, 0, 0], "hdr_light": z(-8.0), "hdr_high": z(-8.0), "hdr_spec": z(-8.0)}),
            json!({"log_shadow": [0, 0, 0, 0.3], "log_mid": [0, 0, 0, -0.2], "log_high": [0, 0, 0, -0.3]}),
            json!({"log_high": [0, 0, 0, -0.4]}),
            json!({"log_mid": [0, 0, 0, -0.4]}),
        ] {
            let r = ramp_through(std::slice::from_ref(&all), out);
            assert!(reversal(&r) < 1.1e-3, "{all} {out}: {} codes", reversal(&r) * 1023.0);
        }
    }
    assert!(graded > 60, "zones do something: {graded}");
    // what was asked for arrives: two stops less at the top, nothing below the zone
    let (a, b) = (ramp_through(&[json!({"hdr_high": z(-2.0)})], "pq"), ramp_through(&[], "pq"));
    let at = |r: &[f32], ev: f64| pq_to_nits(r[((ev + 10.0) / 18.0 * 511.0).round() as usize] as f64);
    assert!((at(&a, 6.0) / at(&b, 4.0) - 1.0).abs() < 0.03 && (at(&a, -2.0) / at(&b, -2.0) - 1.0).abs() < 0.02);
}
/// P-8: codes are rounded, not cut off: neutral chroma is the middle code, means are right, and what is a code stays one.
#[test]
fn codes_are_rounded_and_neutral_stays_neutral() {
    let q = &gpu().main;
    for (four, bits, seed) in
        [(b"x444", 10u32, 0u32), (b"x444", 10, 77), (b"x422", 10, 77), (b"x420", 10, 77), (b"xf44", 10, 77), (b"420v", 8, 77)]
    {
        let full = four[1] == b'f';
        let (w, h) = (256usize, 64usize);
        // columns of 4 px: a fine neutral gradient
        let half4 = |v: f32| [half::f16::from_f32(v); 3].map(|v| v.to_le_bytes());
        let px = |i: usize| half4(0.2 + (i % w) as f32 * 0.0005).concat().into_iter().chain(half::f16::ONE.to_le_bytes());
        let t = q.texture_from(w as u32, h as u32, fmt::RGBA16F, &(0..w * h).flat_map(px).collect::<Vec<u8>>());
        let mut cmd = q.cmd("t");
        let pb: NewPixelBuffer = PixelBuffer::new(w as u32, h as u32, fourcc(four)).unwrap();
        to_pixel_buffer(&mut cmd, &t, &pb, 1, if full { Levels::Full } else { Levels::Video }, seed).unwrap();
        cmd.commit().wait().unwrap();
        let pb = pb.freeze();
        let code = |plane: usize, x: usize, y: usize, c: usize| -> f64 {
            let mut v = 0f64;
            pb.map_read(plane, |d, bpr| {
                v = if bits == 8 {
                    d[y * bpr + x * if plane == 0 { 1 } else { 2 } + c] as f64
                } else {
                    let o = y * bpr + x * if plane == 0 { 2 } else { 4 } + c * 2;
                    let raw = u16::from_le_bytes([d[o], d[o + 1]]);
                    assert_eq!(raw & 63, 0, "{}: a code with a fraction, {raw}", String::from_utf8_lossy(four));
                    (raw >> 6) as f64
                }
            })
            .unwrap();
            v
        };
        let (cw, ch) = match four[2] {
            b'2' if four[3] == b'0' => (2, 2),
            b'2' => (2, 1),
            _ => (1, 1),
        };
        let (cw, ch) = if bits == 8 { (2, 2) } else { (cw, ch) };
        let mid = (1u32 << (bits - 1)) as f64;
        for y in (0..h / ch).step_by(3) {
            for x in (0..w / cw).step_by(5) {
                assert_eq!((code(1, x, y, 0), code(1, x, y, 1)), (mid, mid), "{} at {x} {y}", String::from_utf8_lossy(four));
            }
        }
        let s = (1u32 << (bits - 8)) as f64;
        let (mut sum, mut worst) = (0.0, 0f64);
        for x in 0..w {
            let v = half::f16::from_f32(0.2 + x as f32 * 0.0005).to_f64();
            let want = if full { v * ((1u32 << bits) - 1) as f64 } else { (16.0 + 219.0 * v) * s };
            let mean = (0..h).map(|y| code(0, x, y, 0)).sum::<f64>() / h as f64;
            sum += mean - want;
            worst = worst.max((mean - want).abs());
        }
        let name = String::from_utf8_lossy(four);
        // without noise a gradient is rounded, with noise every column has the right mean
        assert!((sum / w as f64).abs() < if seed == 0 { 0.06 } else { 0.02 }, "{name} {seed}: bias {}", sum / w as f64);
        assert!(worst < if seed == 0 { 0.502 } else { 0.18 }, "{name} {seed}: worst column {worst}");
    }
}
/// P-16: pictures are kept in half floats; they are rounded to them, so white is white and values are right on average.
#[test]
fn half_floats_are_rounded() {
    for (src, out) in [("rec709", "display-p3"), ("srgb", "rec709"), ("rec709", "pq"), ("rec709", "rec709")] {
        let w = through(src, out, [1.0; 3], |_, _| {});
        let want = if out == "pq" { nits_to_pq(203.0) } else { 1.0 };
        assert!(w.iter().all(|v| (v - want).abs() < 2.6e-4), "{src} {out}: white {w:?}, want {want}");
    }
    let (w, h) = (256usize, 4usize);
    let pic = Pic::from_fn(w, h, |_, _, x, _| {
        let v = 0.3 + 0.0027 * x as f32;
        [v, v, v, 1.0]
    });
    let s = Setup::space(w as u32, h as u32, "srgb");
    let (p, q) = s.build();
    let f = frame_rgba(&pic);
    let got = render_plan(&Plan::build(&p, &q, Time::ZERO, &opts(w as u32, h as u32)), &move |_: &Need| Some(f.clone()));
    let bias: f64 = (0..w)
        .map(|x| {
            let v = half::f16::from_f32(pic.at(x, 1)[0]).to_f64();
            got.at(x, 1)[0] as f64 - Transfer::Gamma24.encode(Transfer::Srgb.decode(v))
        })
        .sum::<f64>()
        / w as f64;
    assert!(bias.abs() < 4e-5, "mean error {bias:e}");
}
/// A-46: stops are where the picture has them: of a rendered output on its curve, of log and linear outputs where the light is.
#[test]
fn stops_follow_what_the_picture_went_through() {
    use pn_render::scopes::{Scale, ticks};
    use pn_render::viewer::FalseColor;
    let outs = ["acescg", "slog3-sgamut3cine", "davinci-intermediate", "rec709", "display-p3", "pq", "hlg"].map(|o| (o, 203.0f32));
    // reference white moves the rendering of HDR outputs, and the scale with it
    for (out, white) in outs.into_iter().chain([("pq", 100.0), ("hlg", 100.0)]) {
        let peak = if is_hdr(sp(out)) { 1000.0 } else { 100.0 };
        let t = ticks(Scale::Stops, sp(out), &Rendering { peak, white, ..Default::default() });
        for s in [-2i32, 0, 2] {
            let label = match s {
                0 => "0".to_string(),
                s if s > 0 => format!("+{s}"),
                s => format!("\u{2212}{}", -s),
            };
            let at = t.iter().find(|x| x.text.as_deref() == Some(label.as_str())).unwrap().v;
            let shown = through("linear-rec709", out, [0.18 * 2f64.powi(s); 3], |p, _| p.color.paper_white = white)[1];
            assert!(
                (at - shown).abs() < 3e-3 * shown.abs().max(1.0),
                "{out} white {white}: stop {s} drawn at {at}, the picture has it at {shown}"
            );
        }
    }
    // false colour: the limits of scene outputs are scene light
    let (zones, light) = FalseColor::Stops.zones(sp("acescg"), &Rendering::default());
    let grey = zones.iter().find(|z| z.en == "Mid grey").unwrap();
    assert!(light && grey.lo < 0.18 && grey.hi > 0.18 && (grey.lo / (0.18 * 0.5f32.sqrt()) - 1.0).abs() < 1e-3, "{:?}", (grey.lo, grey.hi));
}
