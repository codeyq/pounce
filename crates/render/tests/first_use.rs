//! The first use of a transition or an effect makes nothing on the thread that draws: the launch has made it. One test in a process of its own,
//! since another one might make what this one counts.
mod common;
use common::*;
use pn_base::*;
use pn_gpu::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

/// Timelines as people have them: the first use at a size that is not the one it was warmed at.
const SIZE: (u32, u32) = (1920, 1080);

/// Effects that do nothing at their defaults.
fn settings(id: &str) -> Value {
    match id {
        "lens_distortion" => json!({"amount": 30}),
        "corner_pin" => json!({"top_left": [0.1, 0.12], "bottom_right": [0.95, 0.8]}),
        "color_space_transform" => json!({"in_space": "rec709", "out_space": "slog3-sgamut3cine"}),
        "lut" => json!({"path": "builtin:teal_orange"}),
        "ocio" => json!({"mode": "cdl", "slope": [1.2, 1.0, 0.8], "saturation": 0.7}),
        "camera_shake" => json!({"motion_blur": 50}),
        _ => json!({}),
    }
}
fn at(space: &str, clip: impl Fn(&mut Setup), frames: &dyn Frames) -> u64 {
    let mut s = Setup::space(SIZE.0, SIZE.1, space);
    clip(&mut s);
    let (p, sq) = s.build();
    let plan = Plan::build(&p, &sq, Time::SECOND, &RenderOpts { quality: Quality::Normal, ..RenderOpts::new(SIZE.0, SIZE.1) });
    draw(&plan, frames)
}
/// What this thread had to make to draw it.
fn draw(plan: &Plan, frames: &dyn Frames) -> u64 {
    let q = &gpu().main;
    let t = q.texture(plan.opts.w, plan.opts.h, fmt::RGBA16F);
    let before = made_here();
    let mut cmd = q.cmd("first use");
    Renderer::global().render(&mut cmd, plan, frames, &t, q).unwrap();
    let n = made_here() - before;
    if n > 0 {
        println!("{:?}", pn_gpu::made_here_since(before))
    }
    cmd.commit().wait().unwrap();
    n
}
/// A transition in the middle of what the engine would render, between two clips of video.
fn transition(space: &str, kind: &str, progress: f32, frames: &dyn Frames) -> u64 {
    let (p, s) = Setup::space(SIZE.0, SIZE.1, space).build();
    let t = s.rate.snap_down(Time::from_secs(1.5));
    let mut plan = Plan::build(&p, &s, t, &RenderOpts { quality: Quality::Normal, ..RenderOpts::new(SIZE.0, SIZE.1) });
    let Some(Item::Layer(a)) = plan.items.pop() else { panic!("one layer expected") };
    let mut b = a.clone();
    let mut need = plan.needs[0].clone();
    need.media = 4242;
    plan.needs.push(need);
    b.content = Content::Frame { need: 1, blend: None };
    let matte = (kind == "matte_wipe").then(|| {
        let need = Need { media: 4343, ..plan.needs[0].clone() };
        plan.needs.push(need);
        let pipeline = ColorPipeline { mode: PipelineMode::Bypass, ..Default::default() };
        // the picture that drives a wipe is one of a display, whatever the footage is
        Box::new(Layer {
            content: Content::Frame { need: 2, blend: None },
            pipeline,
            grade: None,
            src_space: pn_color::space("rec709"),
            ..a.clone()
        })
    });
    let tr = Transition { kind: kind.into(), dur: Time::SECOND, ..Default::default() };
    let seed = b.clip.id;
    plan.items.push(Item::Transition { tr, progress, a: Some(a), b: Some(b), matte, seed });
    draw(&plan, frames)
}
#[test]
fn first_uses_make_nothing() {
    let before = made_here();
    pn_render::warm_here();
    println!("made ahead: {}", made_here() - before);
    let pic = scene(Scene::Vista, SIZE.0 as usize, SIZE.1 as usize);
    let list: Vec<FrameRef> = (0..7).map(|i| frame_idx(&pic, i)).collect();
    let frames = move |n: &Need| Some(list[(n.about().secs() * 24.0).round() as usize % 7].clone());
    let mut made = vec![];
    for space in ["rec709", "slog3-sgamut3cine"] {
        // what every layer of video needs, whatever is on it: it is made here and is no first use of a transition
        at(space, |_| (), &frames);
        for s in schemas::TRANSITIONS.iter().filter(|s| s.id != "audio_fade") {
            for progress in [0.1, 0.5, 0.9] {
                let n = transition(space, s.id, progress, &frames);
                if n > 0 {
                    made.push(format!("{space}: transition {} at {progress}: {n}", s.id))
                }
            }
        }
        for s in schemas::VIDEO_FX {
            let n = at(space, |c| c.clip.fx = vec![effect(s.id, settings(s.id))], &frames);
            if n > 0 {
                made.push(format!("{space}: effect {}: {n}", s.id))
            }
        }
    }
    println!("{} first uses that make something:\n{}", made.len(), made.join("\n"));
    assert!(made.is_empty(), "{made:#?}");
}
