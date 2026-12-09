//! CPU side of every rendered frame: evaluating the timeline, compiling grades, LUTs, shaders.
use crate::harness::*;
use crate::result::Kind;
use crate::scene::{self, LayerSpec, Nodes, R60};
use pn_base::*;
use pn_color::*;
use pn_gpu::gpu;
use pn_model::*;
use pn_render::grade::compile;
use pn_render::luts::LutStore;
use pn_render::*;
use std::sync::Arc;

pub fn add(s: &mut Suite) {
    plans(s);
    grades(s);
    shaders(s);
}
fn opts() -> RenderOpts {
    RenderOpts::new(3840, 2160)
}
fn plans(s: &mut Suite) {
    for (n, spec) in [(1usize, "1 layer"), (4, "4 layers"), (16, "16 layers")] {
        s.add(Weight::Cpu, format!("plan.build.{n}"), format!("evaluate a timeline frame with {spec}, graded"), move |c| {
            let v = vec![LayerSpec { nodes: 4, kind: Nodes::Rich, ..Default::default() }; n];
            let (p, q) = scene::layers(3840, 2160, &v, |_, _, _| {});
            let o = opts();
            c.cpu(|| Plan::build(&p, &q, Time::ZERO, &o));
            Ok(())
        });
        if n == 4 {
            s.key()
        }
    }
    s.add(Weight::Cpu, "plan.build.5k", "evaluate a frame of the 5,000-clip project (8 video tracks)", |c| {
        let p = Arc::new(scene::project(5_000));
        let q = p.active().context("sequence")?.clone();
        let (o, n) = (opts(), q.frame_count());
        let mut f = 0;
        c.cpu(|| {
            f = (f + 7919) % n;
            Plan::build(&p, &q, R60.from_frame(f), &o)
        });
        Ok(())
    });
    s.add(Weight::Cpu, "plan.build.50k", "evaluate a frame of the 50,000-clip project", |c| {
        let p = Arc::new(scene::project(50_000));
        let q = p.active().context("sequence")?.clone();
        let (o, n) = (opts(), q.frame_count());
        let mut f = 0;
        c.cpu(|| {
            f = (f + 7919) % n;
            Plan::build(&p, &q, R60.from_frame(f), &o)
        });
        Ok(())
    });
    s.add(Weight::Cpu, "plan.build.nested", "evaluate compound clips nested 4 deep, 2 tracks each", |c| {
        let (p, _) = scene::layers(3840, 2160, &[LayerSpec::default(), LayerSpec::default()], |_, _, _| {});
        let mut p = (*p).clone();
        let mut inner = p.active_sequence;
        for _ in 0..4 {
            let mut tracks = vec![];
            for _ in 0..2 {
                let (id, t) = (p.new_id(), p.new_id());
                let clip = Clip { id, kind: ClipKind::Compound, sequence: inner, dur: Time::SECOND, ..Default::default() };
                tracks.push(Arc::new(Track { id: t, clips: vec![Arc::new(clip)], ..Default::default() }));
            }
            inner = p.add_sequence(Sequence { rate: R60, video: tracks, ..Default::default() });
        }
        let p = Arc::new(p);
        let q = p.seq(inner).context("outer sequence")?.clone();
        let o = opts();
        let plan = Plan::build(&p, &q, Time::ZERO, &o);
        c.param("needs", plan.all_needs().len());
        c.cpu(|| Plan::build(&p, &q, Time::ZERO, &o));
        Ok(())
    });
    s.add(Weight::Cpu, "plan.build.transition", "evaluate the middle of a cross dissolve", |c| {
        let (p, q) = scene::layers(3840, 2160, &[LayerSpec::default()], |_, _, _| {});
        let (mut p, mut q) = ((*p).clone(), (*q).clone());
        let mut t = (*q.video[0]).clone();
        let mut b = (*t.clips[0]).clone();
        (b.id, b.start, b.head) = (p.new_id(), Time::SECOND, Some(Transition::default()));
        t.clips.push(Arc::new(b));
        q.video[0] = Arc::new(t);
        p.sequences.insert(q.id, Arc::new(q));
        let p = Arc::new(p);
        let q = p.active().context("sequence")?.clone();
        let o = opts();
        ensure!(matches!(Plan::build(&p, &q, Time::SECOND, &o).items.first(), Some(Item::Transition { .. })), "no transition at the cut");
        c.cpu(|| Plan::build(&p, &q, Time::SECOND, &o));
        Ok(())
    });
    s.add(Weight::Cpu, "plan.geometry", "layer geometry (homography, bounds)", |c| {
        let (_, q) = scene::layers(3840, 2160, &[LayerSpec { pip: true, ..Default::default() }], |_, _, _| {});
        let clip = q.video[0].clips[0].clone();
        c.cpu(|| geometry(&clip, Time::ZERO, 3840.0, 2160.0, &q, 3840, 2160));
        Ok(())
    });
}
fn grades(s: &mut Suite) {
    for kind in [Nodes::Light, Nodes::Rich] {
        for n in [1usize, 4, 10, 20] {
            s.add(
                Weight::Cpu,
                format!("grade.compile.n{n}.{}", kind.name()),
                format!("compile {n} {} nodes to GPU data (every layer, every frame)", kind.name()),
                move |c| {
                    let mut p = Project::default();
                    let g = scene::grade(&mut p, n, kind, "");
                    let sp = space("davinci-intermediate");
                    // the window and curve data must be there, otherwise this measures an error path
                    let x = compile(&g, Time::ZERO, sp, 16.0 / 9.0, LutStore::global());
                    ensure!(x.nodes.len() == n, "{} of {n} nodes compiled", x.nodes.len());
                    c.cpu(|| compile(&g, Time::ZERO, sp, 16.0 / 9.0, LutStore::global()).sig);
                    Ok(())
                },
            );
            if n == 4 && kind == Nodes::Rich {
                s.key()
            }
        }
    }
    s.add(Weight::Cpu, "grade.compile.n4.rich.kept", "the same 4 rich nodes again: what a frame sees of a grade that stands still", |c| {
        let mut p = Project::default();
        let g = Arc::new(scene::grade(&mut p, 4, Nodes::Rich, ""));
        let env = grade::Env { space: space("davinci-intermediate"), aspect: 16.0 / 9.0, shown: Rendering::default(), key: None, keep: None, white: grade::SCENE_WHITE, full: grade::SCENE_WHITE, above: false, picture: None };
        let cache = grade_cache::GradeCache::default();
        ensure!(cache.compile(&g, Time::ZERO, &env, LutStore::global()).nodes.len() == 4, "the nodes do not compile");
        c.cpu(|| cache.compile(&g, Time::ZERO, &env, LutStore::global()).sig);
        Ok(())
    });
    s.key();
    s.add(Weight::Cpu, "grade.jit_source", "generate specialised shader source for 10 rich nodes", |c| {
        let mut p = Project::default();
        let g = scene::grade(&mut p, 10, Nodes::Rich, "");
        let x = compile(&g, Time::ZERO, space("davinci-intermediate"), 16.0 / 9.0, LutStore::global());
        c.cpu(|| x.jit_source());
        Ok(())
    });
    s.add(Weight::Cpu, "grade.lut_lookup", "LUT texture by id, cached (per node and frame)", |c| {
        LutStore::global().texture("builtin:teal_orange")?;
        c.cpu(|| LutStore::global().texture("builtin:teal_orange").is_ok());
        Ok(())
    });
    for n in [33usize, 65] {
        s.add(Weight::Gpu, format!("grade.lut_upload.{n}"), format!("upload a {n}³ LUT as an RGBA32F 3D texture"), move |c| {
            let d = Lut::identity(n).rgba();
            c.cpu(|| pn_gpu::autorelease(|| gpu().main.texture3d([n as u32; 3], &d)));
            Ok(())
        });
    }
}
fn shaders(s: &mut Suite) {
    // the OS caches compiled shaders by source; a unique comment defeats it
    fn unique() -> u64 {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos() as u64);
        t ^ N.fetch_add(1 << 48, std::sync::atomic::Ordering::Relaxed)
    }
    let source = |program: &str| {
        let body = include_str!("../../../render/src/shaders/layer.metal")
            .replace("//@@XFORM@@", include_str!("../../../render/src/shaders/xform.metal"));
        format!("{}\n{}\n{}", MSL, include_str!("../../../render/src/shaders/bound.metal"), body.replace("//@@GRADE@@", program))
    };
    s.add(Weight::Cpu, "grade.shader.base", "compile the layer shader library from source, cold", move |c| {
        c.events("", c.scaled(8), |_| gpu().compile("bench", &format!("// {}\n{}", unique(), source(""))).map(|_| ()))
    });
    for n in [1usize, 4, 10] {
        s.add(Weight::Cpu, format!("grade.shader.jit{n}"), format!("compile the specialised library of {n} rich nodes, cold"), move |c| {
            let mut p = Project::default();
            let g = scene::grade(&mut p, n, Nodes::Rich, "");
            let x = compile(&g, Time::ZERO, space("davinci-intermediate"), 16.0 / 9.0, LutStore::global());
            let jit = x.jit_source();
            c.events("", c.scaled(6), |_| gpu().compile("bench", &format!("// {}\n{}", unique(), source(&jit))).map(|_| ()))
        });
    }
    s.add(Weight::Cpu, "grade.shader.pipeline", "create one specialised compositing pipeline, cold", move |c| {
        c.events("", c.scaled(6), |i| {
            let lib = gpu().compile("bench", &format!("// {}\n{}", unique(), source("")))?;
            let k = [
                (0, pn_gpu::Const::Uint(0)),
                (1, pn_gpu::Const::Uint(1)),
                (2, pn_gpu::Const::Uint(1)),
                (3, pn_gpu::Const::Uint(0)),
                (4, pn_gpu::Const::Uint(1)),
                (5, pn_gpu::Const::Uint(4)),
                (6, pn_gpu::Const::Uint(i as u32 & 1)),
            ];
            let d = pn_gpu::PipelineDesc {
                vs: "full_vs",
                fs: "layer_fs",
                color: &[pn_gpu::fmt::RGBA16F],
                blend: pn_gpu::Blend::None,
                constants: &k,
            };
            gpu().render_pipeline(&lib, &d).map(|_| ())
        })?;
        c.note("includes the cold library compile; subtract grade.shader.base");
        Ok(())
    });
    s.add(Weight::Cpu, "grade.shader.warm", "library lookup of an already compiled source (hash of 60 kB)", move |c| {
        let src = source("");
        gpu().compile("bench", &src)?;
        c.param("bytes", src.len());
        c.cpu(|| gpu().compile("bench", &src).is_ok());
        c.value("source_bytes", Kind::Info, src.len() as f64);
        Ok(())
    });
}
