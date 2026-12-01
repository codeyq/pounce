//! GPU cost of the grading pipeline at UHD: cargo run -p pn-render --release --example bench_grade
use pn_base::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const W: u32 = 3840;
const H: u32 = 2160;

/// Deterministic 10-bit 4:2:0 noise-and-gradient frame.
fn frame() -> FrameRef {
    let mut pb = PixelBuffer::new(W, H, fourcc(b"x420")).unwrap();
    let mut seed = 1u32;
    let mut noise = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 24
    };
    pb.map_write(0, |d, bpr| {
        for y in 0..H as usize {
            for x in 0..W as usize {
                let v = (64 + (x * 700 / W as usize) as u32 + noise() / 4).min(1023) as u16;
                d[y * bpr + x * 2..][..2].copy_from_slice(&(v << 6).to_le_bytes());
            }
        }
    })
    .unwrap();
    pb.map_write(1, |d, bpr| {
        for y in 0..H as usize / 2 {
            for x in 0..W as usize {
                let v = 512 + (x % 97) as u16 - 48;
                d[y * bpr + x * 2..][..2].copy_from_slice(&(v << 6).to_le_bytes());
            }
        }
    })
    .unwrap();
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(pb.format(), i).unwrap()).unwrap()).collect();
    Arc::new(VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: Time::SECOND,
        crop: [0.0, 0.0, W as f32, H as f32],
        layout: Layout::BiPlanar { chroma_w: 2, chroma_h: 2, bits: 10 },
        color: FrameColor { matrix: 9, ..Default::default() },
        planes,
        concealed: false,
    })
}
fn scene(layers: usize, nodes: usize, rich: bool, lut: bool) -> (ProjectRef, SequenceRef) {
    let mut p = Project::default();
    let v = VideoStream { width: W, height: H, rate: FrameRate::new(60, 1), frames: 600, bit_depth: 10, chroma: 420, ..Default::default() };
    let info = MediaInfo { video: vec![v], duration: Time::SECOND * 10, color_space: "slog3-sgamut3cine".into(), range_hint: -1, ..Default::default() };
    let m = p.add_media(MediaItem { path: "/synthetic".into(), info, ..Default::default() });
    let ns = schemas::node();
    let mut tracks = vec![];
    for l in 0..layers {
        let mut c = Clip { id: p.new_id(), media: m, dur: Time::SECOND, ..Default::default() };
        if l > 0 {
            c.video.set(schemas::clip_video(), "zoom", [0.4, 0.4, 0., 0.], None).unwrap();
            c.video.set(schemas::clip_video(), "position", [l as f32 * 200.0, 100.0, 0., 0.], None).unwrap();
        }
        if nodes > 0 {
            let mut g = Grade::default();
            let mut last = 0;
            for k in 0..nodes {
                let mut n = Node { id: p.new_id(), inputs: vec![last], ..Default::default() };
                n.params.set_f(ns, "exposure", 0.3).unwrap();
                n.params.set(ns, "gain", [1.05, 1.0, 0.95, 1.0], None).unwrap();
                n.params.set(ns, "lift", [0.0, 0.0, 0.01, 0.0], None).unwrap();
                n.params.set_f(ns, "saturation", 1.1).unwrap();
                n.params.set_f(ns, "contrast", 1.08).unwrap();
                if rich {
                    n.curves.y = vec![[0.0, 0.0], [0.3, 0.27], [0.6, 0.64], [1.0, 1.0]];
                    n.curves.hue_sat = vec![[0.1, 0.6], [0.5, 0.45], [0.8, 0.55]];
                    n.params.set(ns, "hdr_light", [0.1, 0.0, -0.4, 1.0], None).unwrap();
                    if k % 2 == 1 {
                        n.params.set_f(ns, "qual_on", 1.0).unwrap();
                        n.params.set(ns, "qual_hue", [0.1, 0.2, 0.05, 0.0], None).unwrap();
                        n.windows.push(Window { id: 1000 + k as u64, ..Default::default() });
                    }
                    if lut && k == nodes - 1 {
                        n.lut = "builtin:teal_orange".into();
                    }
                }
                last = n.id;
                g.nodes.push(n);
            }
            g.output = last;
            c.grade = Some(Arc::new(g));
        }
        let tid = p.new_id();
        tracks.push(Arc::new(Track { id: tid, clips: vec![Arc::new(c)], ..Default::default() }));
    }
    let sid = p.add_sequence(Sequence { width: W, height: H, rate: FrameRate::new(60, 1), video: tracks, ..Default::default() });
    let p = Arc::new(p);
    let s = p.seq(sid).unwrap().clone();
    (p, s)
}
fn main() {
    let f = frame();
    let q = &gpu().main;
    println!("{:<46} {:>9} {:>9} {:>9}", "UHD scene", "JIT ms", "VM ms", "encode µs");
    let cases: [(&str, usize, usize, bool, bool); 8] = [
        ("log decode + DRT", 1, 0, false, false),
        ("+ 1 primary node", 1, 1, false, false),
        ("+ 4 primary nodes", 1, 4, false, false),
        ("+ 10 primary nodes", 1, 10, false, false),
        ("+ 4 rich nodes (curves, HDR, qualifier, window)", 1, 4, true, false),
        ("+ 10 rich nodes + LUT", 1, 10, true, true),
        ("4 layers, 2 primary nodes each", 4, 2, false, false),
        ("8 layers, 4 rich nodes each", 8, 4, true, false),
    ];
    for (name, l, n, rich, lut) in cases {
        let (p, s) = scene(l, n, rich, lut);
        let mut row = vec![];
        let mut enc = 0.0;
        for quality in [Quality::High, Quality::Draft] {
            let r = Renderer::new().unwrap();
            let plan = Plan::build(&p, &s, Time::ZERO, &RenderOpts { quality, ..RenderOpts::new(W, H) });
            let mut best = f64::MAX;
            for i in 0..14 {
                // a fresh renderer keeps the interpreter for the Draft row: skip the frames after its JIT lands
                let t = q.texture(W, H, fmt::RGBA16F);
                let mut cmd = q.cmd("bench");
                let f2 = f.clone();
                let t0 = std::time::Instant::now();
                let info = r.render(&mut cmd, &plan, &move |_: &Need| Some(f2.clone()), &t, q).unwrap();
                let e = t0.elapsed().as_secs_f64() * 1e6;
                let ms = cmd.commit().wait().unwrap().gpu_ms;
                if quality == Quality::Draft && (i > 1 || info.jit) && n > 0 {
                    break;
                }
                best = best.min(ms);
                if i > 4 {
                    enc = e;
                }
            }
            row.push(best);
        }
        println!("{:<46} {:>9.2} {:>9.2} {:>9.0}", name, row[0], row[1], enc);
    }
}
