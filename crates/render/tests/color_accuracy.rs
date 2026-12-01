//! GPU pipeline vs the f64 reference for every camera space, range, matrix, bit depth and pipeline mode.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

/// 16×16 patches of arbitrary R'G'B' code values in a 4:4:4 10-bit buffer (each patch 8×8 px).
fn frame(codes: &[[f64; 3]], matrix: u16, full: bool) -> FrameRef {
    let (w, h) = (128u32, 128u32);
    let mut pb = PixelBuffer::new(w, h, fourcc(if full { b"xf44" } else { b"x444" })).unwrap();
    let m = uniforms::rgb_to_yuv(matrix);
    let conv = |c: [f64; 3]| -> [u16; 3] { let y = m.apply(c); let q = if full { [y[0] * 1023.0, y[1] * 1023.0 + 512.0, y[2] * 1023.0 + 512.0] } else { [64.0 + 876.0 * y[0], 512.0 + 896.0 * y[1], 512.0 + 896.0 * y[2]] }; q.map(|v| (v.round().clamp(0.0, 1023.0) as u16) << 6) };
    let at = |x: usize, y: usize| conv(*codes.get(y / 8 * 16 + x / 8).unwrap_or(&[0.0; 3]));
    pb.map_write(0, |d, bpr| for y in 0..h as usize { for x in 0..w as usize { d[y * bpr + x * 2..][..2].copy_from_slice(&at(x, y)[0].to_le_bytes()) } }).unwrap();
    pb.map_write(1, |d, bpr| for y in 0..h as usize { for x in 0..w as usize { let c = at(x, y); d[y * bpr + x * 4..][..2].copy_from_slice(&c[1].to_le_bytes()); d[y * bpr + x * 4 + 2..][..2].copy_from_slice(&c[2].to_le_bytes()) } }).unwrap();
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    Arc::new(VideoFrame { pb, index: 0, pts: Time::ZERO, dur: Time::SECOND, crop: [0.0, 0.0, 128.0, 128.0], layout: Layout::BiPlanar { chroma_w: 1, chroma_h: 1, bits: 10 }, color: FrameColor { matrix, full_range: full, ..Default::default() }, planes, concealed: false })
}
/// The code values as actually quantized into the buffer.
fn quantized(c: [f64; 3], matrix: u16, full: bool) -> [f64; 3] {
    let y = uniforms::rgb_to_yuv(matrix).apply(c);
    let q = if full { [y[0] * 1023.0, y[1] * 1023.0 + 512.0, y[2] * 1023.0 + 512.0] } else { [64.0 + 876.0 * y[0], 512.0 + 896.0 * y[1], 512.0 + 896.0 * y[2]] }.map(|v| v.round().clamp(0.0, 1023.0) / 1023.0);
    let (m, off, _) = uniforms::yuv_matrix(matrix, full, 10);
    m.apply([q[0] - off[0], q[1] - off[1], q[2] - off[2]])
}
fn project(space: &str, f: impl FnOnce(&mut Project, &mut Clip)) -> (ProjectRef, SequenceRef) {
    let mut p = Project::default();
    let v = VideoStream { width: 128, height: 128, coded_w: 128, coded_h: 128, par: 1.0, rate: FrameRate::new(60, 1), frames: 600, duration: Time::SECOND * 10, bit_depth: 10, chroma: 444, ..Default::default() };
    let m = p.add_media(MediaItem { name: "m".into(), path: "/synthetic".into(), info: MediaInfo { video: vec![v], duration: Time::SECOND * 10, color_space: space.into(), range_hint: -1, ..Default::default() }, ..Default::default() });
    let mut c = Clip { id: p.new_id(), media: m, dur: Time::SECOND, ..Default::default() };
    f(&mut p, &mut c);
    let tid = p.new_id();
    let s = Sequence { width: 128, height: 128, rate: FrameRate::new(60, 1), video: vec![Arc::new(Track { id: tid, clips: vec![Arc::new(c)], ..Default::default() })], ..Default::default() };
    let sid = p.add_sequence(s);
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    (p, s)
}
fn render(p: &ProjectRef, s: &SequenceRef, f: &FrameRef) -> Image {
    let plan = Plan::build(p, s, Time::ZERO, &RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(128, 128) });
    let f = f.clone();
    let (img, info) = render_image(&gpu().main, &plan, &move |_: &Need| Some(f.clone())).unwrap();
    assert!(info.complete);
    img
}
fn patch(i: &Image, k: usize) -> [f32; 4] { i.px[(k / 16 * 8 + 4) * 128 + k % 16 * 8 + 4] }
fn test_codes() -> Vec<[f64; 3]> {
    let mut v = vec![];
    for i in 0..64 { v.push([i as f64 / 63.0; 3]) }
    let mut s = 12345u32;
    let mut r = || { s = s.wrapping_mul(1664525).wrapping_add(1013904223); (s >> 16) as f64 / 65535.0 };
    while v.len() < 256 { let b = 0.15 + 0.6 * r(); v.push([0, 1, 2].map(|_| (b + (r() - 0.5) * 0.35).clamp(0.02, 0.95))) }
    v
}
#[test]
fn managed_matches_reference_for_every_space() {
    let codes = test_codes();
    let mut worst = (0.0f64, String::new());
    for def in SPACES {
        for (matrix, full) in [(1u16, false), (9, false), (9, true)] {
            let f = frame(&codes, matrix, full);
            let (p, s) = project(def.id, |_, _| {});
            let img = render(&p, &s, &f);
            let out = space("rec709");
            let src = def.space;
            let drt = src.scene_referred() || src.tf == Transfer::Pq;
            for (k, c) in codes.iter().enumerate() {
                let q = quantized(*c, matrix, full);
                let lin = q.map(|x| src.tf.decode(x));
                let want = if drt { let w = space("davinci-intermediate"); let n = w.tf; let nl = src.gamut.to(w.gamut).apply(lin); let nl = nl.map(|x| n.decode(n.encode(x))); DrtParams::new(Drt::Pounce, w.gamut, out, 100.0).clip(src.tf.sensor_clip()).apply(nl) } else if src == out { q } else { src.gamut.to(out.gamut).apply(lin).map(|x| out.tf.encode(x)) };
                let got = patch(&img, k);
                for ch in 0..3 {
                    let d = (got[ch] as f64 - want[ch]).abs();
                    let tol = if src.tf == Transfer::Linear || src.tf == Transfer::ACEScc { 0.012 } else { 0.0025 };
                    if d > worst.0 { worst = (d, format!("{} m{matrix} full{full} patch {k} {c:?} ch{ch} got {} want {}", def.id, got[ch], want[ch])) }
                    assert!(d <= tol * (1.0 + want[ch].abs()), "{} m{matrix} full{full} patch {k} {c:?} ch{ch} got {} want {}", def.id, got[ch], want[ch]);
                }
            }
        }
    }
    println!("worst error {:.5} ({})", worst.0, worst.1);
}
#[test]
fn camera_lut_is_exact() {
    let codes = test_codes();
    let l = Lut::from_fn(33, "t", |v| [v[0].powf(0.8) * 0.9 + v[1] * 0.1, (v[1] * 1.1 - 0.02).clamp(0.0, 1.0), v[2] * v[2]]);
    let path = std::env::temp_dir().join("pn_test_cam.cube");
    std::fs::write(&path, l.to_cube()).unwrap();
    for sp in ["slog3-sgamut3cine", "nlog", "dlogm", "applelog"] {
        let f = frame(&codes, 1, false);
        let (p, s) = project(sp, |p, _| p.camera_rules.push(CameraRule { matches: sp.into(), pipeline: ColorPipeline { mode: PipelineMode::Lut, lut: path.to_string_lossy().into(), ..Default::default() } }));
        let img = render(&p, &s, &f);
        for (k, c) in codes.iter().enumerate() {
            let want = l.sample(quantized(*c, 1, false).map(|x| x as f32));
            let got = patch(&img, k);
            for ch in 0..3 { assert!((got[ch] - want[ch]).abs() < 0.0012, "{sp} patch {k} ch{ch} {} {}", got[ch], want[ch]) }
        }
    }
}
#[test]
fn bypass_and_rec709_are_identity() {
    let codes = test_codes();
    let f = frame(&codes, 1, false);
    for (sp, mode) in [("rec709", PipelineMode::Inherit), ("nlog", PipelineMode::Bypass)] {
        let (p, s) = project(sp, |p, _| p.color.defaults.mode = if mode == PipelineMode::Inherit { PipelineMode::Managed } else { mode });
        let img = render(&p, &s, &f);
        for (k, c) in codes.iter().enumerate() { let want = quantized(*c, 1, false); let got = patch(&img, k); for ch in 0..3 { assert!((got[ch] as f64 - want[ch]).abs() < 0.0006, "{sp} {k} {} {}", got[ch], want[ch]) } }
    }
}
fn graded(sp: &str, g: impl Fn(&mut Node)) -> Image {
    let codes = test_codes();
    let f = frame(&codes, 1, false);
    let (p, s) = project(sp, |p, c| { let mut gr = pn_model::edit::default_grade(p); g(&mut gr.nodes[0]); c.grade = Some(Arc::new(gr)) });
    render(&p, &s, &f)
}
#[test]
fn grade_tools_do_what_they_say() {
    let ns = schemas::node();
    let base = graded("slog3-sgamut3cine", |_| {});
    // +1 stop equals the same linear scene at double light
    let up = graded("slog3-sgamut3cine", |n| n.params.set_f(ns, "exposure", 1.0).unwrap());
    let sl = space("slog3-sgamut3cine");
    let w = space("davinci-intermediate");
    let d = DrtParams::new(Drt::Pounce, w.gamut, space("rec709"), 100.0).clip(sl.tf.sensor_clip());
    for (k, c) in test_codes().iter().enumerate().skip(64).step_by(7) {
        let lin = sl.gamut.to(w.gamut).apply(quantized(*c, 1, false).map(|x| sl.tf.decode(x) * 2.0));
        let want = d.apply(lin);
        let got = patch(&up, k);
        for ch in 0..3 { assert!((got[ch] as f64 - want[ch]).abs() < 0.004, "{k} {} {}", got[ch], want[ch]) }
    }
    // saturation 0 -> in node space all channels equal -> neutral output
    let mono = graded("slog3-sgamut3cine", |n| n.params.set_f(ns, "saturation", 0.0).unwrap());
    for k in 64..256 { let p = patch(&mono, k); assert!((p[0] - p[1]).abs() < 0.01 && (p[1] - p[2]).abs() < 0.01, "{p:?}") }
    // warmer temp raises R/B ratio, tint + adds magenta (less green)
    let warm = graded("slog3-sgamut3cine", |n| n.params.set_f(ns, "temp", 40.0).unwrap());
    let (b, a) = (patch(&base, 28), patch(&warm, 28));
    assert!(a[0] / a[2] > b[0] / b[2] * 1.05, "{a:?} {b:?}");
    let mag = graded("slog3-sgamut3cine", |n| n.params.set_f(ns, "tint", 40.0).unwrap());
    let a = patch(&mag, 28);
    assert!(a[1] / (a[0] + a[2]) < b[1] / (b[0] + b[2]) * 0.99, "{a:?} {b:?}");
    // identity curve / neutral nodes change nothing; S-curve raises contrast
    let id = graded("slog3-sgamut3cine", |n| n.curves.y = vec![[0.0, 0.0], [0.5, 0.5], [1.0, 1.0]]);
    for k in 0..256 { let (x, y) = (patch(&id, k), patch(&base, k)); for ch in 0..3 { assert!((x[ch] - y[ch]).abs() < 2e-3) } }
    let sc = graded("slog3-sgamut3cine", |n| n.curves.y = vec![[0.0, 0.0], [0.25, 0.18], [0.45, 0.5], [1.0, 1.0]]);
    assert!(patch(&sc, 40)[1] > patch(&base, 40)[1] && patch(&sc, 12)[1] < patch(&base, 12)[1]);
    // window limits the effect
    let win = graded("slog3-sgamut3cine", |n| { n.params.set_f(ns, "exposure", 2.0).unwrap(); let mut w = Window { id: 99, kind: WindowType::Circle, ..Default::default() }; w.params.set(schemas::window(), "center", [0.78, 0.094, 0., 0.], None).unwrap(); w.params.set(schemas::window(), "size", [0.08, 0.08, 0., 0.], None).unwrap(); n.windows.push(w) });
    let inside = 28; // neutral ramp patch under the window
    let outside = 12 * 16 + 12;
    assert!(patch(&win, inside)[1] > patch(&base, inside)[1] + 0.05);
    assert!((patch(&win, outside)[1] - patch(&base, outside)[1]).abs() < 1e-3);
    // luma qualifier only touches highlights
    let q = graded("slog3-sgamut3cine", |n| { n.params.set_f(ns, "exposure", -1.0).unwrap(); n.params.set_f(ns, "qual_on", 1.0).unwrap(); n.params.set_f(ns, "qual_mode", 2.0).unwrap(); n.params.set(ns, "qual_lum", [0.6, 1.0, 0.1, 0.0], None).unwrap() });
    assert!((patch(&q, 10)[1] - patch(&base, 10)[1]).abs() < 1e-3 && patch(&q, 45)[1] < patch(&base, 45)[1] - 0.02);
}
#[test]
fn jit_and_interpreter_agree() {
    let ns = schemas::node();
    let build = |p: &mut Project, c: &mut Clip| {
        let mut g = pn_model::edit::default_grade(p);
        let a = g.nodes[0].id;
        g.nodes[0].params.set(ns, "lift", [0.01, -0.02, 0.0, 0.01], None).unwrap();
        g.nodes[0].params.set(ns, "gamma", [1.1, 0.95, 1.0, 1.05], None).unwrap();
        g.nodes[0].curves.r = vec![[0.0, 0.02], [0.5, 0.55], [1.0, 0.98]];
        let mut b = Node { id: p.new_id(), inputs: vec![a], ..Default::default() };
        b.params.set_f(ns, "saturation", 1.4).unwrap();
        b.params.set_f(ns, "hue", 12.0).unwrap();
        b.params.set(ns, "log_high", [0.02, 0.0, -0.03, 0.0], None).unwrap();
        let mut c2 = Node { id: p.new_id(), inputs: vec![a], ..Default::default() };
        c2.params.set(ns, "hdr_light", [0.2, 0.1, 0.5, 0.8], None).unwrap();
        c2.curves.hue_sat = vec![[0.1, 0.7], [0.5, 0.3], [0.8, 0.6]];
        let m = Node { id: p.new_id(), kind: NodeType::Parallel, inputs: vec![b.id, c2.id], ..Default::default() };
        g.output = m.id;
        g.nodes.extend([b, c2, m]);
        c.grade = Some(Arc::new(g));
    };
    let f = frame(&test_codes(), 1, false);
    let (p, s) = project("nlog", build);
    let hi = render(&p, &s, &f);
    let plan = Plan::build(&p, &s, Time::ZERO, &RenderOpts::new(128, 128));
    // a fresh renderer has no JIT yet: first Normal-quality frame uses the interpreter
    let r = Renderer::new().unwrap();
    let t = gpu().main.texture(128, 128, fmt::RGBA16F);
    let mut cmd = gpu().main.cmd("t");
    let f2 = f.clone();
    let info = r.render(&mut cmd, &plan, &move |_: &Need| Some(f2.clone()), &t, &gpu().main).unwrap();
    cmd.commit().wait().unwrap();
    assert!(!info.jit);
    let lo = read_image(&gpu().main, &t, "rec709").unwrap();
    for (a, b) in hi.px.iter().zip(&lo.px) { for c in 0..3 { assert!((a[c] - b[c]).abs() < 2e-3, "{a:?} {b:?}") } }
}
#[test]
fn encode_planes_round_trip() {
    let codes = test_codes();
    let f = frame(&codes, 1, false);
    let (p, s) = project("rec709", |_, _| {});
    let plan = Plan::build(&p, &s, Time::ZERO, &RenderOpts::new(128, 128));
    for (fmt_, tol) in [(b"x444", 0.0012), (b"x422", 0.0012), (b"x420", 0.0012), (b"420v", 0.004)] {
        let t = gpu().main.texture(128, 128, fmt::RGBA16F);
        let pb = PixelBuffer::new(128, 128, fourcc(fmt_)).unwrap();
        let mut cmd = gpu().main.cmd("enc");
        let f2 = f.clone();
        Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f2.clone()), &t, &gpu().main).unwrap();
        to_pixel_buffer(&mut cmd, &t, &pb, 1, Levels::Video, 0).unwrap();
        cmd.commit().wait().unwrap();
        let pb = pb.freeze();
        let eight = fmt_ == b"420v";
        for k in 0..256 {
            let (x, y) = (k % 16 * 8 + 4, k / 16 * 8 + 4);
            let luma = pb.map_read(0, |d, bpr| if eight { d[y * bpr + x] as f64 / 255.0 } else { (u16::from_le_bytes([d[y * bpr + x * 2], d[y * bpr + x * 2 + 1]]) >> 6) as f64 / 1023.0 }).unwrap();
            let q = quantized(codes[k], 1, false).map(|v| v.clamp(0.0, 1.0));
            let yv = uniforms::rgb_to_yuv(1).apply(q)[0];
            let want = if eight { (16.0 + 219.0 * yv) / 255.0 } else { (64.0 + 876.0 * yv) / 1023.0 };
            assert!((luma - want).abs() < tol, "{} patch {k} {luma} {want}", String::from_utf8_lossy(fmt_));
        }
    }
}
