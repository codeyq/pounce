//! Every effect, transition, generator and title preset of the schema tables, at UHD. New entries appear here by themselves.
use super::gpu::{camera_frame, render_case};
use crate::harness::*;
use crate::scene::{self, LayerSpec};
use pn_base::*;
use pn_gpu::*;
use pn_media::FrameRef;
use pn_model::schemas;
use pn_model::*;
use pn_render::*;
use std::sync::Arc;

const W: u32 = 3840;
const H: u32 = 2160;
fn opts() -> RenderOpts {
    RenderOpts { quality: Quality::High, ..RenderOpts::new(W, H) }
}
fn frame() -> Result<FrameRef> {
    camera_frame(W, H, b"x420")
}
/// Every float at 60 % between its default and the end of its slider: effects that do nothing at their defaults must work here.
fn strong(s: &ParamSchema) -> ParamSet {
    let mut p = ParamSet::default();
    for d in s.defs {
        if matches!(d.ty, ParamType::Float | ParamType::Angle) {
            let _ = p.set(s, d.id, [d.def[0] + (d.smax - d.def[0]) * 0.6, 0., 0., 0.], None);
        }
    }
    p
}
pub fn add(s: &mut Suite) {
    for x in schemas::VIDEO_FX {
        s.add(Weight::Gpu, format!("fx.effect.{}", x.id), format!("{} on a UHD clip", x.en), move |c| {
            let f = frame()?;
            let (p, q) = scene::layers(W, H, &[LayerSpec::default()], |p, _, k| {
                k.fx.push(Effect { params: strong(x), ..Effect::new(p.new_id(), x.id) })
            });
            let (p0, q0) = scene::layers(W, H, &[LayerSpec::default()], |_, _, _| {});
            differs((&p, &q), (&p0, &q0), Time::SECOND / 2, &f, x.id)?;
            render_case(c, &p, &q, Time::SECOND / 2, &opts(), &f, fmt::RGBA16F)
        });
    }
    for x in schemas::TRANSITIONS.iter().filter(|x| x.id != "audio_fade") {
        s.add(Weight::Gpu, format!("fx.transition.{}", x.id), format!("{} between two UHD clips", x.en), move |c| {
            let f = frame()?;
            let (p, q) = transition(x.id)?;
            let (p0, q0) = transition("cross_dissolve")?;
            if x.id != "cross_dissolve" {
                // off the middle, where a symmetric transition could look like a dissolve
                differs((&p, &q), (&p0, &q0), Time::from_secs(0.8), &f, x.id)?;
            }
            render_case(c, &p, &q, Time::SECOND, &opts(), &f, fmt::RGBA16F)
        });
    }
    for x in schemas::GENERATORS {
        s.add(Weight::Gpu, format!("fx.generator.{}", x.id), format!("{} generator at UHD", x.en), move |c| {
            let f = frame()?;
            let (p, q) = generator(x.id);
            if x.id != "solid" {
                let (p0, q0) = generator("solid");
                differs((&p, &q), (&p0, &q0), Time::SECOND / 2, &f, x.id)?;
            }
            render_case(c, &p, &q, Time::SECOND / 2, &opts(), &f, fmt::RGBA16F)
        });
    }
    for (id, about, preset, still) in [
        ("static", "title that does not change: cached after the first frame", 0usize, true),
        ("animated", "title with animated position", 0, false),
    ] {
        s.add(Weight::Gpu, format!("fx.title.{id}"), about, move |c| {
            let f = frame()?;
            let t = schemas::title();
            let name = schemas::TITLE_PRESETS.get(preset).map(|x| x.id).unwrap_or("basic");
            c.param("preset", name);
            let (p, q) = scene::layers(W, H, &[LayerSpec { nodes: 1, ..Default::default() }, LayerSpec::default()], |_, i, k| {
                if i == 1 {
                    (k.kind, k.media) = (ClipKind::Title, 0);
                    k.gen_params.set_text("text", "The quick brown fox 敏捷的棕色狐狸\n跳过了懒狗 jumps over the lazy dog");
                    if !still {
                        let _ = k.gen_params.add_key(t, "size", Keyframe::new(Time::ZERO, 60.0));
                        let _ = k.gen_params.add_key(t, "size", Keyframe::new(Time::SECOND, 140.0));
                    }
                }
            });
            if still {
                return render_case(c, &p, &q, Time::SECOND / 2, &opts(), &f, fmt::RGBA16F);
            }
            // every frame is a new layout
            let r = Renderer::new()?;
            let queue = &gpu().main;
            let o = opts();
            c.gpu(|i| {
                autorelease(|| {
                    let tex = queue.texture(W, H, fmt::RGBA16F);
                    GpuSample::run(
                        || {
                            let plan = Plan::build(&p, &q, scene::R60.from_frame(i as i64 % 60), &o);
                            let mut cmd = queue.cmd("bench.title");
                            let f2 = f.clone();
                            r.render(&mut cmd, &plan, &move |_: &Need| Some(f2.clone()), &tex, queue)?;
                            Ok(cmd.commit())
                        },
                        |f| Ok(f.wait()?.gpu_ms),
                    )
                })
            })
        });
    }
    // neighbourhood work inside nodes
    for (id, about, set) in [
        ("blur", "node blur, 20 px", &[("blur", 20.0f32)][..]),
        ("sharpen", "node sharpening", &[("sharpen", 60.0)]),
        ("mist", "node mist (glow)", &[("mist", 40.0)]),
        ("nr.spatial", "spatial noise reduction, luma and chroma", &[("nr_luma", 30.0), ("nr_chroma", 50.0)]),
        ("nr.temporal", "temporal noise reduction, 2 frames each side", &[("nr_frames", 2.0), ("nr_t_luma", 40.0), ("nr_t_chroma", 40.0)]),
        ("mid_detail", "midtone detail", &[("mid_detail", 40.0)]),
        ("key_blur", "qualifier with blurred key", &[("qual_on", 1.0), ("key_blur", 12.0)]),
    ] {
        s.add(Weight::Gpu, format!("fx.node.{id}"), format!("uhd: {about}"), move |c| {
            let f = frame()?;
            let (p, q) = scene::layers(W, H, &[LayerSpec { nodes: 1, ..Default::default() }], |_, _, k| {
                if let Some(g) = k.grade.as_mut() {
                    for (n, v) in set {
                        Arc::make_mut(g).nodes[0].params.set_f(schemas::node(), n, *v).expect("node parameter");
                    }
                }
            });
            render_case(c, &p, &q, Time::SECOND / 2, &opts(), &f, fmt::RGBA16F)
        });
    }
}
/// Two clips whose pictures differ (the second is a stop brighter), joined by a transition at 1 s.
fn transition(kind: &str) -> Result<(ProjectRef, SequenceRef)> {
    let (p, q) = scene::layers(W, H, &[LayerSpec { nodes: 1, ..Default::default() }], |_, _, _| {});
    let (mut p, mut q) = ((*p).clone(), (*q).clone());
    let mut t = (*q.video[0]).clone();
    let mut b = (*t.clips[0]).clone();
    (b.id, b.start, b.head) = (p.new_id(), Time::SECOND, Some(Transition { kind: kind.into(), ..Default::default() }));
    if let Some(g) = b.grade.as_mut() {
        Arc::make_mut(g).nodes[0].params.set_f(schemas::node(), "exposure", 2.0)?;
    }
    t.clips.push(Arc::new(b));
    q.video[0] = Arc::new(t);
    p.sequences.insert(q.id, Arc::new(q));
    let p = Arc::new(p);
    let q = p.active().context("sequence")?.clone();
    Ok((p, q))
}
fn generator(id: &'static str) -> (ProjectRef, SequenceRef) {
    scene::layers(W, H, &[LayerSpec::default()], |_, _, k| (k.kind, k.media, k.generator) = (ClipKind::Generator, 0, id.into()))
}
/// The renderer logs an effect it does not know and goes on; a benchmark must not take that for a fast effect.
fn differs(a: (&ProjectRef, &SequenceRef), b: (&ProjectRef, &SequenceRef), t: Time, f: &FrameRef, what: &str) -> Result<()> {
    let queue = &gpu().background;
    let px = |(p, q): (&ProjectRef, &SequenceRef)| -> Result<Vec<[f32; 4]>> {
        let plan = Plan::build(p, q, t, &RenderOpts::new(384, 216));
        let f2 = f.clone();
        Ok(render_image(queue, &plan, &move |_: &Need| Some(f2.clone()))?.0.px)
    };
    let (x, y) = (px(a)?, px(b)?);
    let d: f32 = x.iter().zip(&y).map(|(p, q)| (0..4).map(|c| (p[c] - q[c]).abs()).sum::<f32>()).sum::<f32>() / (x.len() * 4) as f32;
    ensure!(d > 2e-4, "'{what}' is not implemented yet (it changes nothing in the picture)");
    Ok(())
}
