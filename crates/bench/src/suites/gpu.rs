//! GPU cost of a frame: log to display, grades, LUTs, layers, transforms, encoder conversion, at HD, UHD and 8K.
use crate::harness::*;
use crate::result::Kind;
use crate::scene::{self, LayerSpec, Nodes};
use pn_base::*;
use pn_gpu::*;
use pn_media::*;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

pub const SIZES: [(&str, u32, u32); 3] = [("hd", 1920, 1080), ("uhd", 3840, 2160), ("8k", 7680, 4320)];

/// Deterministic 10-bit 4:2:0 picture with gradients and noise, as a camera delivers it.
pub fn camera_frame(w: u32, h: u32, fourcc4: &[u8; 4]) -> Result<FrameRef> {
    frame_of(w, h, fourcc4, 48)
}
/// `far`: how far its colours are from grey at the most, in 10-bit codes of chroma.
fn frame_of(w: u32, h: u32, fourcc4: &[u8; 4], far: u16) -> Result<FrameRef> {
    let f = fourcc(fourcc4);
    let wide = !matches!(fourcc4, b"420v" | b"420f" | b"422v");
    let (cw, ch, bits) = match fourcc4 {
        b"420v" | b"420f" => (2u8, 2u8, 8u8),
        b"x422" => (2, 1, 10),
        b"x444" => (1, 1, 10),
        _ => (2, 2, 10),
    };
    let mut pb = PixelBuffer::new(w, h, f)?;
    let mut seed = 1u32;
    let mut noise = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 24
    };
    let max = if wide { 1023 } else { 255 };
    pb.map_write(0, |d, bpr| {
        for y in 0..h as usize {
            for x in 0..w as usize {
                let v = 64 + (x * 700 / w as usize) as u32 + noise() / 4;
                let v = (if wide { v } else { v / 4 }).min(max);
                if wide { d[y * bpr + x * 2..][..2].copy_from_slice(&((v as u16) << 6).to_le_bytes()) } else { d[y * bpr + x] = v as u8 }
            }
        }
    })?;
    let (pw, ph) = pb.plane_size(1);
    pb.map_write(1, |d, bpr| {
        for y in 0..ph as usize {
            for x in 0..pw as usize * 2 {
                let v = 512 + x as u16 % (2 * far + 1) - far;
                if wide { d[y * bpr + x * 2..][..2].copy_from_slice(&(v << 6).to_le_bytes()) } else { d[y * bpr + x] = (v >> 2) as u8 }
            }
        }
    })?;
    let pb = pb.freeze();
    let planes = (0..2).map(|i| pb.texture(i, PixelBuffer::plane_format(f, i).context("plane format")?)).collect::<Result<Vec<_>>>()?;
    Ok(Arc::new(VideoFrame {
        pb,
        index: 0,
        pts: Time::ZERO,
        dur: Time::SECOND,
        crop: [0.0, 0.0, w as f32, h as f32],
        layout: Layout::BiPlanar { chroma_w: cw, chroma_h: ch, bits },
        color: FrameColor { matrix: 9, ..Default::default() },
        planes,
        concealed: false,
    }))
}
/// Renders `plan` repeatedly into pooled targets and reports GPU and encode cost.
pub fn render_case(c: &mut Cx, p: &ProjectRef, q: &SequenceRef, t: Time, o: &RenderOpts, f: &FrameRef, target: Fmt) -> Result<()> {
    let o = &RenderOpts { exact: o.quality == Quality::High, ..o.clone() };
    let r = Renderer::new()?;
    let queue = &gpu().main;
    let mut passes = 0;
    let frame = |_: usize| -> Result<(GpuSample, RenderInfo)> {
        autorelease(|| {
            // (what the product draws this plan into)
            let tex = Plan::build(p, q, t, o).target(queue, target);
            let mut info = RenderInfo::default();
            let g = GpuSample::run(
                || {
                    // a frame as the playback thread makes it: evaluate, encode, commit
                    let plan = Plan::build(p, q, t, o);
                    let mut cmd = queue.cmd("bench");
                    let f2 = f.clone();
                    info = r.render(&mut cmd, &plan, &move |_: &Need| Some(f2.clone()), &tex, queue)?;
                    Ok(cmd.commit())
                },
                |f| Ok(f.wait()?.gpu_ms),
            )?;
            Ok((g, info))
        })
    };
    // specialised shaders arrive asynchronously at draft quality
    for i in 0..60 {
        let (_, info) = frame(i)?;
        passes = info.passes;
        ensure!(info.complete, "the frame is incomplete");
        if info.jit || o.quality == Quality::High {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    c.param("size", format!("{}x{}", o.w, o.h));
    c.param("quality", format!("{:?}", o.quality));
    c.gpu(|i| frame(i).map(|x| x.0))?;
    c.value("passes", Kind::Count, passes as f64);
    // what the GPU is asked for, whatever its clock and whoever else uses it
    let before = count::work();
    let (_, steps) = count::steps(|| frame(0));
    let w = count::work() - before;
    for (k, n) in [("work.passes", w.passes), ("work.draws", w.draws), ("work.kernels", w.kernels), ("work.copies", w.copies)] {
        c.value(k, Kind::Count, n as f64);
    }
    c.value("work.target_bytes", Kind::Bytes, (w.stored + w.loaded) as f64);
    c.value("work.kernel_bytes", Kind::Bytes, w.written as f64);
    c.value("work.turns", Kind::Count, w.turns as f64);
    c.value("work.read_bytes", Kind::Bytes, steps.iter().map(|s| s.read as f64).sum());
    c.value("work.kernel_pixels", Kind::Count, steps.iter().filter(|s| s.kernel).map(|s| (s.size.0 * s.size.1) as f64 * s.draws as f64).sum());
    if std::env::var_os("POUNCE_BENCH_STEPS").is_some() {
        steps.iter().for_each(|s| eprintln!("    {:24} {}x{} {} B, {} draws, given {:.1} MB", s.label, s.size.0, s.size.1, s.size.2, s.draws, s.read as f64 / 1e6));
    }
    Ok(())
}
fn scene_case(s: &mut Suite, id: String, about: String, size: (u32, u32), specs: Vec<LayerSpec>, quality: Quality) {
    s.add(Weight::Gpu, id, about, move |c| {
        let (w, h) = size;
        let f = camera_frame(w, h, b"x420")?;
        let (p, q) = scene::layers(w, h, &specs, |_, _, _| {});
        render_case(c, &p, &q, Time::ZERO, &RenderOpts { quality, ..RenderOpts::new(w, h) }, &f, fmt::RGBA16F)
    });
}
pub fn add(s: &mut Suite) {
    for (name, w, h) in SIZES {
        scene_case(
            s,
            format!("gpu.{name}.log"),
            format!("{name}: S-Log3 4:2:0 10-bit to display, no nodes"),
            (w, h),
            vec![LayerSpec::default()],
            Quality::High,
        );
        if name == "uhd" {
            s.key()
        }
        for kind in [Nodes::Light, Nodes::Rich] {
            for n in [1usize, 4, 10, 20] {
                let spec = LayerSpec { nodes: n, kind, ..Default::default() };
                scene_case(
                    s,
                    format!("gpu.{name}.n{n}.{}", kind.name()),
                    format!("{name}: log to display with {n} {} nodes", kind.name()),
                    (w, h),
                    vec![spec],
                    Quality::High,
                );
                if name == "uhd" && n == 4 && kind == Nodes::Rich {
                    s.key()
                }
            }
        }
        for n in [2usize, 4, 8, 16] {
            let specs: Vec<LayerSpec> = (0..n).map(|i| LayerSpec { nodes: 2, pip: i > 0, ..Default::default() }).collect();
            scene_case(
                s,
                format!("gpu.{name}.layers{n}"),
                format!("{name}: {n} graded layers, all but the first scaled to 40 %"),
                (w, h),
                specs,
                Quality::High,
            );
        }
        let full: Vec<LayerSpec> = (0..4).map(|_| LayerSpec { nodes: 4, kind: Nodes::Rich, ..Default::default() }).collect();
        scene_case(
            s,
            format!("gpu.{name}.full4"),
            format!("{name}: 4 full-size layers with 4 rich nodes each"),
            (w, h),
            full,
            Quality::High,
        );
        if name == "uhd" {
            s.key()
        }
        let lut = LayerSpec { nodes: 1, lut: "builtin:teal_orange".into(), ..Default::default() };
        scene_case(s, format!("gpu.{name}.lut"), format!("{name}: one node with a 33³ LUT"), (w, h), vec![lut], Quality::High);
    }
    features(s);
    let spec = LayerSpec { nodes: 4, kind: Nodes::Rich, ..Default::default() };
    s.add(Weight::Gpu, "gpu.uhd.n4.rich.interpreted", "uhd: 4 rich nodes while the specialised shader is still compiling", move |c| {
        let (w, h) = (3840, 2160);
        let f = camera_frame(w, h, b"x420")?;
        let (p, q) = scene::layers(w, h, std::slice::from_ref(&spec), |_, _, _| {});
        // a fresh renderer per frame never gets its specialised library in time
        let queue = &gpu().main;
        let o = RenderOpts { quality: Quality::Draft, ..RenderOpts::new(w, h) };
        c.gpu(|_| {
            autorelease(|| {
                let r = Renderer::new()?;
                let tex = queue.texture(w, h, fmt::RGBA16F);
                GpuSample::run(
                    || {
                        let plan = Plan::build(&p, &q, Time::ZERO, &o);
                        let mut cmd = queue.cmd("bench");
                        let f2 = f.clone();
                        r.render(&mut cmd, &plan, &move |_: &Need| Some(f2.clone()), &tex, queue)?;
                        Ok(cmd.commit())
                    },
                    |f| Ok(f.wait()?.gpu_ms),
                )
            })
        })
    });
    // transforms and filters
    for (id, about, zoom, src) in [
        ("fit", "8K source on a UHD timeline (box filter)", 1.0f32, (7680u32, 4320u32)),
        ("up", "HD source enlarged on a UHD timeline", 1.0, (1920, 1080)),
        ("zoom", "UHD source at 130 %", 1.3, (3840, 2160)),
        // the light path of the first enlargements (1.0 to 1.3): a slow push-in
        ("push", "UHD source at 110 %, interpolated as light", 1.1, (3840, 2160)),
    ] {
        s.add(Weight::Gpu, format!("gpu.uhd.scale.{id}"), format!("uhd: {about}"), move |c| {
            let f = camera_frame(src.0, src.1, b"x420")?;
            let (p, q) = scene::layers(src.0, src.1, &[LayerSpec { nodes: 1, ..Default::default() }], |_, _, k| {
                k.video.set(schemas::clip_video(), "zoom", [zoom, zoom, 0., 0.], None).expect("zoom");
            });
            let mut q2 = (*q).clone();
            (q2.width, q2.height) = (3840, 2160);
            let q2 = Arc::new(q2);
            render_case(c, &p, &q2, Time::ZERO, &RenderOpts { quality: Quality::High, ..RenderOpts::new(3840, 2160) }, &f, fmt::RGBA16F)
        });
    }
    // lens correction of a clip: one term, and Edge Distortion beside it; "none" is the same layer without it, which costs what it cost before
    for (id, about, distort, edge) in [
        ("none", "no lens correction", 0.0f32, 0.0f32),
        ("barrel", "lens correction of one term (Lens Distortion 0.3)", 0.3, 0.0),
        ("edge", "lens correction with Edge Distortion (0.3, -0.2)", 0.3, -0.2),
    ] {
        s.add(Weight::Gpu, format!("gpu.uhd.lens.{id}"), format!("uhd: one node, {about}"), move |c| {
            let sc = schemas::clip_video();
            if edge != 0.0 && sc.find("distort_edge").is_none() {
                return Err(skipped("this version has no Edge Distortion"));
            }
            let f = camera_frame(3840, 2160, b"x420")?;
            let (p, q) = scene::layers(3840, 2160, &[LayerSpec { nodes: 1, ..Default::default() }], |_, _, k| {
                if distort != 0.0 {
                    k.video.set_f(sc, "distort", distort).expect("distort");
                }
                if edge != 0.0 {
                    k.video.set_f(sc, "distort_edge", edge).expect("distort_edge");
                }
            });
            render_case(c, &p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, ..RenderOpts::new(3840, 2160) }, &f, fmt::RGBA16F)
        });
    }
    for (id, about, space, output) in [
        ("sdr_on_pq", "Rec.709 clip on a PQ timeline", "rec709", "pq"),
        ("sdr_on_hlg", "Rec.709 clip on an HLG timeline", "rec709", "hlg"),
        ("log_on_pq", "S-Log3 clip on a PQ timeline", "slog3-sgamut3cine", "pq"),
        ("log_on_hlg", "S-Log3 clip on an HLG timeline", "slog3-sgamut3cine", "hlg"),
    ] {
        s.add(Weight::Gpu, format!("gpu.uhd.{id}"), format!("uhd: {about}, no nodes"), move |c| {
            let f = camera_frame(3840, 2160, b"x420")?;
            let (mut p, q) = scene::layers(3840, 2160, &[LayerSpec { space, ..Default::default() }], |_, _, _| {});
            Arc::make_mut(&mut p).color.output = output.into();
            render_case(c, &p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, ..RenderOpts::new(3840, 2160) }, &f, fmt::RGBA16F)
        });
    }
    // what a new project renders by, beside the rows above; its cost depends on how much of the picture is colourful
    for (id, about, nodes, far) in [
        ("log_new", "S-Log3 4:2:0 10-bit as a new project renders it, no nodes", 0, 48),
        ("n4.rich_new", "4 rich nodes as a new project renders them", 4, 48),
        ("log_new.vivid", "the same without nodes, most of the picture colourful", 0, 300),
        ("n4.rich_new.vivid", "the same with 4 rich nodes, most of the picture colourful", 4, 300),
        ("log.vivid", "as projects of before render it, most of the picture colourful, no nodes", 0, 300),
        ("n4.rich.vivid", "the same with 4 rich nodes", 4, 300),
    ] {
        s.add(Weight::Gpu, format!("gpu.uhd.{id}"), format!("uhd: {about}"), move |c| {
            let f = frame_of(3840, 2160, b"x420", far)?;
            let (mut p, q) = scene::layers(3840, 2160, &[LayerSpec { nodes, kind: Nodes::Rich, ..Default::default() }], |_, _, _| {});
            if id.contains("_new") {
                Arc::make_mut(&mut p).color = pn_model::ColorSettings::for_new();
            }
            render_case(c, &p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, ..RenderOpts::new(3840, 2160) }, &f, fmt::RGBA16F)
        });
    }
    s.add(Weight::Gpu, "gpu.uhd.motion_blur", "uhd: animated position and rotation with motion blur", |c| {
        let f = camera_frame(3840, 2160, b"x420")?;
        let (p, q) = scene::layers(3840, 2160, &[LayerSpec { nodes: 1, ..Default::default() }], |_, _, k| {
            let sc = schemas::clip_video();
            k.video.set_f(sc, "motion_blur", 1.0).expect("motion blur");
            k.video.add_key(sc, "position", Keyframe::vec(Time::ZERO, [0.0; 4])).expect("key");
            k.video.add_key(sc, "position", Keyframe::vec(Time::SECOND, [2400.0, 900.0, 0., 0.])).expect("key");
            k.video.add_key(sc, "rotation", Keyframe::new(Time::ZERO, 0.0)).expect("key");
            k.video.add_key(sc, "rotation", Keyframe::new(Time::SECOND, 60.0)).expect("key");
        });
        render_case(c, &p, &q, Time::SECOND / 2, &RenderOpts { quality: Quality::High, ..RenderOpts::new(3840, 2160) }, &f, fmt::RGBA16F)
    });
    // source layouts
    for (id, f4) in [("420v", b"420v"), ("x422", b"x422"), ("x444", b"x444")] {
        s.add(Weight::Gpu, format!("gpu.uhd.source.{id}"), format!("uhd: source in {id} with one node"), move |c| {
            let f = camera_frame(3840, 2160, f4)?;
            let (p, q) = scene::layers(3840, 2160, &[LayerSpec { nodes: 1, ..Default::default() }], |_, _, _| {});
            render_case(c, &p, &q, Time::ZERO, &RenderOpts { quality: Quality::High, ..RenderOpts::new(3840, 2160) }, &f, fmt::RGBA16F)
        });
    }
    // what the viewer really draws: window size, display format
    s.add(Weight::Gpu, "gpu.viewer.n4.rich", "viewer: UHD source with 4 rich nodes into a 2560×1440 10-bit target", |c| {
        let f = camera_frame(3840, 2160, b"x420")?;
        let (p, q) = scene::layers(3840, 2160, &[LayerSpec { nodes: 4, kind: Nodes::Rich, ..Default::default() }], |_, _, _| {});
        render_case(c, &p, &q, Time::ZERO, &RenderOpts { quality: Quality::Normal, ..RenderOpts::new(2560, 1440) }, &f, fmt::BGR10A2)
    });
    for (name, w, h) in SIZES {
        for f4 in [b"x420", b"x422", b"x444"] {
            s.add(
                Weight::Gpu,
                format!("gpu.{name}.encode.{}", String::from_utf8_lossy(f4)),
                format!("{name}: composite to encoder {} planes", String::from_utf8_lossy(f4)),
                move |c| {
                    let queue = &gpu().background;
                    let src = queue.texture(w, h, fmt::RGBA16F);
                    let pb = PixelBuffer::new(w, h, fourcc(f4))?;
                    let mut k = 0;
                    c.gpu(|_| {
                        autorelease(|| {
                            k += 1;
                            GpuSample::run(
                                || {
                                    let mut cmd = queue.cmd("bench.encode");
                                    to_pixel_buffer(&mut cmd, &src, &pb, 1, pn_render::Levels::Video, k)?;
                                    Ok(cmd.commit())
                                },
                                |f| Ok(f.wait()?.gpu_ms),
                            )
                        })
                    })
                },
            );
            if name == "uhd" && f4 == b"x420" {
                s.key()
            }
        }
    }
    display(s);
    s.add(Weight::Gpu, "gpu.readback.uhd", "read a UHD composite back to f32 (stills, MCP frames)", |c| {
        let queue = &gpu().background;
        let src = queue.texture(3840, 2160, fmt::RGBA16F);
        c.events("", c.scaled(16), |_| autorelease(|| read_image(queue, &src, "rec709-g24").map(|i| drop(i.px))))
    });
    s.add(Weight::Gpu, "gpu.submit", "empty command buffer, commit to completion", |c| {
        let queue = &gpu().main;
        c.gpu(|_| autorelease(|| GpuSample::run(|| Ok(queue.cmd("bench.empty").commit()), |f| Ok(f.wait()?.gpu_ms))))
    });
}

/// What each tool of a node costs: eight nodes that use only this tool, compared with eight plain nodes (`per_node` is the difference).
fn features(s: &mut Suite) {
    type Set = fn(&mut Node);
    fn p(n: &mut Node, id: &str, v: [f32; 4]) {
        n.params.set(schemas::node(), id, v, None).expect("node parameter")
    }
    const FEATURES: &[(&str, &str, Set)] = &[
        ("balance", "exposure and white balance", |n| {
            p(n, "exposure", [0.3, 0., 0., 0.]);
            p(n, "temp", [12.0, 0., 0., 0.])
        }),
        ("wheels", "lift, gamma, gain", |n| {
            p(n, "lift", [0.0, 0.0, 0.01, 0.0]);
            p(n, "gamma", [1.02, 1.0, 0.98, 1.0]);
            p(n, "gain", [1.05, 1.0, 0.95, 1.0])
        }),
        ("log", "log wheels", |n| {
            p(n, "log_shadow", [0.02, 0.0, 0.0, 0.0]);
            p(n, "log_high", [0.0, 0.02, 0.0, 0.0])
        }),
        ("hdr", "one HDR zone", |n| p(n, "hdr_light", [0.1, 0.0, -0.4, 1.0])),
        ("contrast", "contrast", |n| p(n, "contrast", [1.2, 0., 0., 0.])),
        ("saturation", "saturation", |n| p(n, "saturation", [1.2, 0., 0., 0.])),
        ("hue", "hue rotation", |n| p(n, "hue", [12.0, 0., 0., 0.])),
        ("boost", "colour boost", |n| p(n, "color_boost", [30.0, 0., 0., 0.])),
        ("recovery", "shadows and highlights", |n| {
            p(n, "shadows", [30.0, 0., 0., 0.]);
            p(n, "highlights", [-30.0, 0., 0., 0.])
        }),
        ("mixer", "RGB mixer", |n| p(n, "mix_r", [0.9, 0.1, 0.0, 0.0])),
        ("softclip", "soft clip", |n| p(n, "soft_high", [30.0, 0., 0., 0.])),
        ("curve_y", "luma curve", |n| n.curves.y = vec![[0.0, 0.0], [0.3, 0.27], [0.6, 0.64], [1.0, 1.0]]),
        ("curve_rgb", "three channel curves", |n| {
            let c = vec![[0.0, 0.0], [0.3, 0.27], [0.6, 0.64], [1.0, 1.0]];
            (n.curves.r, n.curves.g, n.curves.b) = (c.clone(), c.clone(), c)
        }),
        ("curve_hue_sat", "hue against saturation curve", |n| n.curves.hue_sat = vec![[0.1, 0.6], [0.5, 0.45], [0.8, 0.55]]),
        ("curve_hue3", "three hue curves", |n| {
            let c = vec![[0.1, 0.6], [0.5, 0.45], [0.8, 0.55]];
            (n.curves.hue_hue, n.curves.hue_sat, n.curves.hue_lum) = (c.clone(), c.clone(), c)
        }),
        ("lut33", "33³ LUT", |n| n.lut = "builtin:teal_orange".into()),
        ("qualifier", "HSL qualifier with saturation", |n| {
            p(n, "qual_on", [1.0, 0., 0., 0.]);
            p(n, "qual_hue", [0.1, 0.2, 0.05, 0.0]);
            p(n, "saturation", [1.2, 0., 0., 0.])
        }),
        ("window_circle", "circle window with saturation", |n| {
            n.windows.push(Window { id: n.id + 500_000, ..Default::default() });
            p(n, "saturation", [1.2, 0., 0., 0.])
        }),
        ("window_bezier", "bezier window of 8 points with saturation", |n| {
            let points = (0..24).map(|k| [0.5 + 0.25 * (k as f32 * 0.2618).cos(), 0.5 + 0.3 * (k as f32 * 0.2618).sin()]).collect();
            n.windows.push(Window { id: n.id + 500_000, kind: WindowType::Bezier, points, ..Default::default() });
            p(n, "saturation", [1.2, 0., 0., 0.])
        }),
    ];
    const N: usize = 8;
    for (id, about, set) in FEATURES {
        s.add(Weight::Gpu, format!("gpu.feature.{id}"), format!("uhd, GPU cost of one tool: {about}"), move |c| {
            let (w, h) = (3840, 2160);
            let f = camera_frame(w, h, b"x420")?;
            // exposure keeps every node alive in both variants
            let build = |with: bool| {
                scene::layers(w, h, &[LayerSpec::default()], |p0, _, k| {
                    let mut g = Grade::default();
                    let mut last = 0;
                    for _ in 0..N {
                        let mut n = Node { id: p0.new_id(), inputs: vec![last], ..Default::default() };
                        if with {
                            set(&mut n)
                        } else {
                            p(&mut n, "offset", [0.001, 0., 0., 0.])
                        }
                        last = n.id;
                        g.nodes.push(n);
                    }
                    g.output = last;
                    k.grade = Some(Arc::new(g));
                })
            };
            // (the specialised shader of both: what plays, not what stands in while it is compiled)
            let o = RenderOpts { quality: Quality::High, exact: true, ..RenderOpts::new(w, h) };
            let r = Renderer::new()?;
            let queue = &gpu().main;
            let cost = |(p, q): &(ProjectRef, SequenceRef)| -> Result<f64> {
                autorelease(|| {
                    let tex = queue.texture(w, h, fmt::RGBA16F);
                    let plan = Plan::build(p, q, Time::ZERO, &o);
                    let mut cmd = queue.cmd("bench.feature");
                    let f2 = f.clone();
                    r.render(&mut cmd, &plan, &move |_: &Need| Some(f2.clone()), &tex, queue)?;
                    Ok(cmd.commit().wait()?.gpu_ms * 1e6)
                })
            };
            let (a, b) = (build(false), build(true));
            for _ in 0..6 {
                cost(&a)?;
                cost(&b)?;
            }
            // interleaved, so that clocks and neighbours affect both alike
            let (mut va, mut vb) = (vec![], vec![]);
            for _ in 0..c.scaled(24) {
                va.push(cost(&a)?);
                vb.push(cost(&b)?);
            }
            let (ma, mb) = (crate::stats::sorted(&va)[va.len() / 8], crate::stats::sorted(&vb)[vb.len() / 8]);
            c.gpu_spread(&va);
            c.metric("gpu", Kind::Gpu, &vb);
            c.metric("plain", Kind::Info, &va);
            c.value("per_node", Kind::Gpu, (mb - ma) / N as f64);
            Ok(())
        });
    }
}

/// What the viewer and the scopes add to a finished frame.
fn display(s: &mut Suite) {
    use pn_render::scopes::{AnalyzeOpts, Scope, ScopeStyle, Source, analyze};
    use pn_render::viewer::{Viewer, ViewerParams};
    /// A graded camera picture of this size.
    fn picture(w: u32, h: u32) -> Result<Source> {
        let f = camera_frame(w, h, b"x420")?;
        let (p, q) = scene::layers(w, h, &[LayerSpec { nodes: 1, ..Default::default() }], |_, _, _| {});
        let plan = Plan::build(&p, &q, Time::ZERO, &RenderOpts::new(w, h));
        let queue = &gpu().main;
        let tex = queue.texture(w, h, fmt::RGBA16F);
        let mut cmd = queue.cmd("bench.picture");
        Renderer::global().render(&mut cmd, &plan, &move |_: &Need| Some(f.clone()), &tex, queue)?;
        cmd.commit().wait()?;
        Ok(Source { tex, space: plan.out, rendering: plan.rendering() })
    }
    for (id, w, h) in [("hd", 1920u32, 1080u32), ("4k60", 3840, 2160), ("8k", 7680, 4320)] {
        s.add(
            Weight::Gpu,
            format!("gpu.scopes.{id}"),
            format!("waveform, parade, vectorscope and histogram of a {w}×{h} frame, drawn at 960×540 each"),
            move |c| {
                let src = picture(w, h)?;
                let queue = &gpu().main;
                let want = [Scope::Waveform, Scope::RgbParade, Scope::Vectorscope, Scope::Histogram];
                let (o, st) = (AnalyzeOpts::default(), ScopeStyle::default());
                c.gpu(|_| {
                    autorelease(|| {
                        GpuSample::run(
                            || {
                                let mut cmd = queue.cmd("bench.scopes");
                                let a = analyze(&mut cmd, queue, &src, &want, &o)?;
                                for k in want {
                                    let t = a.draw(&mut cmd, queue, k, &st, 960, 540)?;
                                    cmd.keep(t);
                                }
                                Ok(cmd.commit())
                            },
                            |f| Ok(f.wait()?.gpu_ms),
                        )
                    })
                })
            },
        );
        if id == "4k60" {
            s.key()
        }
    }
    for (id, kind) in [
        ("waveform", Scope::Waveform),
        ("parade", Scope::RgbParade),
        ("vectorscope", Scope::Vectorscope),
        ("vectorscope_hls", Scope::VectorscopeHls),
        ("histogram", Scope::Histogram),
        ("cie", Scope::Cie1931),
    ] {
        s.add(
            Weight::Gpu,
            format!("gpu.scope.{id}"),
            "one scope of a UHD picture, analysed and drawn at 1000×1000 pixels of a Retina screen; `draw`: drawing alone",
            move |c| {
                let src = picture(3840, 2160)?;
                let queue = &gpu().main;
                let (o, st) = (AnalyzeOpts::default(), ScopeStyle { scale_factor: 2.0, ..Default::default() });
                c.gpu(|_| {
                    autorelease(|| {
                        GpuSample::run(
                            || {
                                let mut cmd = queue.cmd("bench.scope");
                                let a = analyze(&mut cmd, queue, &src, &[kind], &o)?;
                                let t = a.draw(&mut cmd, queue, kind, &st, 1000, 1000)?;
                                cmd.keep(t);
                                Ok(cmd.commit())
                            },
                            |f| Ok(f.wait()?.gpu_ms),
                        )
                    })
                })
            },
        );
        s.add(Weight::Gpu, format!("gpu.scope.{id}.draw"), "the drawing of that scope alone, 1000×1000 pixels of a Retina screen", move |c| {
            let src = picture(3840, 2160)?;
            let queue = &gpu().main;
            let (o, st) = (AnalyzeOpts::default(), ScopeStyle { scale_factor: 2.0, ..Default::default() });
            let mut cmd = queue.cmd("bench.scope.analyze");
            let a = analyze(&mut cmd, queue, &src, &[kind], &o)?;
            cmd.commit().wait()?;
            c.gpu(|_| {
                autorelease(|| {
                    GpuSample::run(
                        || {
                            let mut cmd = queue.cmd("bench.scope.draw");
                            let t = a.draw(&mut cmd, queue, kind, &st, 1000, 1000)?;
                            cmd.keep(t);
                            Ok(cmd.commit())
                        },
                        |f| Ok(f.wait()?.gpu_ms),
                    )
                })
            })
        });
    }
    for (id, about, zoom) in [("fit", "UHD frame fitted into 2560×1440", 1.0f32), ("pixel", "UHD frame at 100 %", 1.5)] {
        s.add(Weight::Gpu, format!("gpu.viewer.show.{id}"), format!("viewer pass: {about}, 10-bit"), move |c| {
            let src = picture(3840, 2160)?;
            let queue = &gpu().main;
            let target = queue.texture(2560, 1440, fmt::BGR10A2);
            let area = [0.0, 0.0, 2560.0, 1440.0];
            let mut v = Viewer::new();
            let p = ViewerParams::new(ViewerParams::fit((3840, 2160), area, zoom, [0.0; 2]), area);
            c.gpu(|_| {
                autorelease(|| {
                    GpuSample::run(
                        || {
                            let mut cmd = queue.cmd("bench.viewer");
                            v.draw(&mut cmd, queue, &src, None, &p, &target)?;
                            Ok(cmd.commit())
                        },
                        |f| Ok(f.wait()?.gpu_ms),
                    )
                })
            })
        });
    }
}
