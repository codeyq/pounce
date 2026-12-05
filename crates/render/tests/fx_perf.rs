//! GPU time of every effect, transition and grade operation at 3840x2160 with the budgets they have to keep. Run alone on a quiet machine:
//! `cargo test --release -p pn-render --test fx_perf -- --ignored --nocapture`.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 3840;
const H: u32 = 2160;
/// Budgets in ms at Normal quality (the best of several runs), net of drawing the clip into a picture once, which a whole stack shares.
const COMMON: f64 = 2.0;
const LIGHT: f64 = 3.0;
const HEAVY: f64 = 8.0;

fn budget(id: &str) -> f64 {
    match id {
        "glow" | "halation" | "soft_focus" | "light_rays" | "sharpen" | "unsharp_mask" => LIGHT,
        "film_look" => 4.5, // halation, stock and grain
        // many moments of the clip, each drawn
        "echo" => 12.0,
        "smear" => 20.0,
        "time_displace" => 20.0,
        "stop_motion" => 4.0,
        // (eight steps there and back; a copy of a recording takes twelve)
        "motion_deblur" => 30.0,
        // (nothing is found in a recording here but what `deep` makes)
        "dust" => 30.0,
        "relight" => 20.0,
        "sky" | "face" | "surface" => 16.0,
        "patch" | "remove" | "repair_frame" | "dead_pixels" | "retouch" => 8.0,
        "depth" | "emboss" | "dither" | "halftone" | "pin_warp" => 4.0,
        "border" => 10.0,
        "noise_reduction" => 5.0,
        "lens_blur"
        | "tilt_shift"
        | "radial_blur"
        | "zoom_blur"
        | "directional_blur"
        | "box_blur"
        | "kaleidoscope"
        | "camera_shake"
        | "chroma_key"
        | "beauty"
        | "deband"
        | "dehaze"
        | "old_film"
        | "glitch"
        | "edge_detect"
        | "warp"
        | "lens_distortion"
        | "corner_pin"
        | "flicker_removal"
        | "chromatic_aberration"
        | "focus"
        | "haze"
        | "prism"
        | "pencil"
        | "watercolor"
        | "abstraction"
        | "curve_warp"
        | "detail_recovery" => HEAVY,
        _ => COMMON,
    }
}
/// The whole picture with both clips drawn (about 2 ms of it): at 4K60 half of a frame is left for what else the timeline has.
fn transition_budget(id: &str) -> f64 {
    match id {
        "morph_cut" | "spin" | "film_burn" => 9.0,
        "zoom_blur" | "whip_pan" | "split" | "shake" | "film_strip" => 8.0,
        "push" | "slide" | "cover" => 6.0,
        "blur_dissolve" | "glitch" | "luma_fade" | "flash" | "gradient_wipe" | "page_turn" | "light_leak" | "cube" | "flip"
        | "pixelate" | "matte_wipe" => 5.0,
        _ => 3.5,
    }
}
fn settings(id: &str) -> Value {
    match id {
        "lens_distortion" => json!({"amount": 30}),
        "corner_pin" => json!({"top_left": [0.1, 0.12], "bottom_right": [0.95, 0.8]}),
        "color_space_transform" => json!({"in_space": "rec709", "out_space": "slog3-sgamut3cine"}),
        "lut" => json!({"path": "builtin:teal_orange"}),
        "ocio" => json!({"mode": "cdl", "slope": [1.2, 1.0, 0.8], "saturation": 0.7}),
        "camera_shake" => json!({"motion_blur": 50}),
        "noise_reduction" => json!({"frames": 0}),
        "border" => json!({"radius": 40}),
        "haze" => json!({"turbulence": 60, "rays": 50}),
        "pin_warp" => json!({"to1": [0.3, 0.22], "to4": [0.7, 0.8]}),
        "curve_warp" => json!({"top_a": [0.33, 0.1], "top_b": [0.66, 0.1]}),
        _ => found_active(id).unwrap_or(json!({})),
    }
}
fn ms(clip: impl Fn(&mut Setup), frames: &(dyn Fn(&Need) -> Option<FrameRef> + Sync), q: Quality) -> f64 {
    let mut s = Setup::new(W, H);
    clip(&mut s);
    let (p, sq) = s.build();
    let o = RenderOpts { quality: q, exact: true, ..RenderOpts::new(W, H) };
    let plan = Plan::build(&p, &sq, Time::SECOND, &o);
    gpu_ms(&plan, &frames, 2);
    gpu_ms(&plan, &frames, 6)
}
#[test]
#[ignore = "performance: needs a quiet machine"]
fn effects_keep_their_budgets() {
    deep();
    // neighbouring frames are different frames (of the same picture)
    let pic = scene(Scene::Vista, W as usize, H as usize);
    let list: Vec<FrameRef> = (0..7).map(|i| frame_idx(&pic, i)).collect();
    let frames = |n: &Need| Some(list[(n.about().secs() * 24.0).round() as usize % 7].clone());
    let qs = [Quality::Draft, Quality::Normal, Quality::High];
    // an effect that does nothing: drawing the clip into a picture and compositing that
    let base = qs.map(|q| ms(|c| c.clip.fx = vec![effect("lut", json!({}))], &frames, q));
    println!("{:28} {:6.2} {:6.2} {:6.2}   (subtracted below)", "clip through a picture", base[0], base[1], base[2]);
    let mut over = vec![];
    for s in schemas::VIDEO_FX {
        let t: Vec<f64> =
            qs.iter().zip(base).map(|(q, b)| ms(|c| c.clip.fx = vec![effect(s.id, settings(s.id))], &frames, *q) - b).collect();
        println!("{:28} {:6.2} {:6.2} {:6.2}", s.id, t[0], t[1], t[2]);
        if t[1] > budget(s.id) {
            over.push(format!("{} {:.2} > {:.1}", s.id, t[1], budget(s.id)))
        }
    }
    let nodes = [
        ("node blur 20", json!({"blur": 20}), COMMON),
        ("node sharpen", json!({"sharpen": 80}), LIGHT),
        ("node mist", json!({"mist": 50}), LIGHT),
        ("node mid detail", json!({"mid_detail": 50}), LIGHT),
        ("node spatial NR", json!({"nr_luma": 40, "nr_chroma": 40}), 5.0),
        ("node temporal NR n=1", json!({"nr_frames": 1, "nr_t_luma": 40, "nr_t_chroma": 40}), HEAVY),
        ("node temporal NR n=2", json!({"nr_frames": 2, "nr_t_luma": 40, "nr_t_chroma": 40}), 14.0),
        // counted (fx/key/tests.rs), not timed yet: printed and not judged
        ("node key grow 8", json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.4, 1.0, 0.1, 0.0], "qual_grow": 8, "saturation": 80}), f64::INFINITY),
        ("node key grow 64", json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.4, 1.0, 0.1, 0.0], "qual_grow": 64, "saturation": 80}), f64::INFINITY),
    ];
    for (name, v, limit) in nodes {
        if v.as_object().unwrap().keys().any(|k| schemas::node().find(k).is_none()) {
            println!("{name:28} no such parameter");
            continue;
        }
        let t: Vec<f64> = qs
            .iter()
            .zip(base)
            .map(|(q, b)| {
                ms(
                    |c| {
                        let mut n = Node { id: 5, ..Default::default() };
                        for (k, x) in v.as_object().unwrap() {
                            n.params.set_json(schemas::node(), k, x, None).unwrap()
                        }
                        c.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: 5, ..Default::default() }));
                    },
                    &frames,
                    *q,
                ) - b
            })
            .collect();
        println!("{name:28} {:6.2} {:6.2} {:6.2}", t[0], t[1], t[2]);
        if t[1] > limit {
            over.push(format!("{name} {:.2} > {limit}", t[1]))
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}
#[test]
#[ignore = "performance: needs a quiet machine"]
fn transitions_keep_their_budgets() {
    let (a, b) = (scene_frame(Scene::Vista, W as usize, H as usize), scene_frame(Scene::Chart, W as usize, H as usize));
    let frames = move |n: &Need| Some(if n.media == 4242 { b.clone() } else { a.clone() });
    let mut over = vec![];
    for s in schemas::TRANSITIONS.iter().filter(|s| s.id != "audio_fade") {
        let mut t = vec![];
        for q in [Quality::Draft, Quality::Normal, Quality::High] {
            let (p, sq) = Setup::new(W, H).build();
            let mut plan = Plan::build(&p, &sq, Time::SECOND, &RenderOpts { quality: q, exact: true, ..RenderOpts::new(W, H) });
            let Some(Item::Layer(la)) = plan.items.pop() else { panic!() };
            let (mut lb, mut need) = (la.clone(), plan.needs[0].clone());
            need.media = 4242;
            plan.needs.push(need);
            lb.content = Content::Frame { need: 1, blend: None };
            plan.items.push(Item::Transition {
                tr: Transition { kind: s.id.into(), ..Default::default() },
                progress: 0.45,
                seed: la.clip.id,
                a: Some(la),
                b: Some(lb),
                matte: None,
            });
            gpu_ms(&plan, &frames, 2);
            t.push(gpu_ms(&plan, &frames, 6));
        }
        println!("{:28} {:6.2} {:6.2} {:6.2}", s.id, t[0], t[1], t[2]);
        if t[1] > transition_budget(s.id) {
            over.push(format!("{} {:.2} > {:.1}", s.id, t[1], transition_budget(s.id)))
        }
    }
    assert!(over.is_empty(), "{over:#?}");
}
