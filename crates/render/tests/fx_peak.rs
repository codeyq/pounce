//! No effect that does not say that it adds light may raise the peak of a picture. Light is measured on the display, in SDR, PQ and HLG, of a flat
//! picture and of one with texture and detail, against the same picture without the effect.
mod common;
use common::*;
use pn_base::*;
use pn_model::schemas;
use pn_render::*;
use serde_json::json;

const W: usize = 480;
const H: usize = 270;
/// Effects that say that they add light or contrast, and how: the picture's own peak is no limit to them. In HDR they add no more than in SDR.
const ADDS: [(&str, &str); 24] = [
    ("negative", "a scene of its own: its brightest is the densest part of the film"),
    ("relight", "lights of its own"),
    ("sky", "a sky of its own, and its light on what stands before it"),
    ("haze", "light of the air"),
    ("detail_recovery", "as much overshoot at edges as is allowed"),
    ("glow", "light of the bright parts"),
    ("halation", "light of the bright parts"),
    ("light_rays", "light of the bright parts"),
    ("soft_focus", "a veil over the picture"),
    ("lens_blur", "highlight boost"),
    ("film_look", "the stock's curve, halation and grain"),
    ("film_grain", "grain"),
    ("old_film", "flicker, bright scratches and dust"),
    ("sharpen", "overshoot at edges"),
    ("unsharp_mask", "overshoot at edges"),
    ("dehaze", "contrast"),
    ("beauty", "brightening"),
    ("noise_reduction", "what it takes out of single pixels"),
    ("sky_gradient", "colour of its own"),
    ("lens_flare", "a light of its own"),
    ("clarity", "contrast of a size of detail"),
    ("vhs", "noise of a tape"),
    ("jpeg_damage", "steps of a coder"),
    ("color_compress", "a colour as bright as it was: its strongest channel may be stronger"),
];
/// Effects that paint in a colour, invert or put levels: up to white, or to the next level.
const PAINTS: [&str; 15] = ["depth", "emboss", "pencil", "watercolor", "abstraction", "halftone", "dither", "border", "edge_detect", "invert", "tint", "drop_shadow", "split_tone", "threshold", "bevel"];
/// Resampling in between pixels overshoots (cubic, as everywhere). camera_shake: single pixels beside tiny lamps up to x1.58 in HDR; its 99.9th percentile up to
/// x1.14 in HDR and x1.07 in SDR on the scenes of `fx_outputs`, which limits it to x1.15 on snow, night and sunset. Listed, not mended.
const RESAMPLED: [&str; 2] = ["chromatic_aberration", "camera_shake"];

fn out(id: &str) -> (&'static str, f32) {
    match id {
        "pq" => ("pq", 0.58),   // 200 nits
        "hlg" => ("hlg", 0.72), // about 200 nits of 1000
        _ => ("rec709", 0.7),
    }
}
fn picture(flat: f32, textured: bool) -> Pic {
    if !textured {
        return Pic::flat(W, H, [flat, flat * 0.9, flat * 0.8, 1.0]);
    }
    let s = scene(Scene::Portrait, W, H);
    let top = s.px.iter().flat_map(|p| [p[0], p[1], p[2]]).fold(0f32, f32::max);
    Pic::from_fn(W, H, |_, _, x, y| {
        let c = s.at(x as usize, y as usize);
        [c[0] / top * flat, c[1] / top * flat, c[2] / top * flat, 1.0]
    })
}
/// Largest light of a channel on the display, in units of the output.
fn peak(space: &str, p: &Pic) -> f32 {
    let tf = pn_color::find_space(space).unwrap().space.tf;
    let top = p.px.iter().flat_map(|c| [c[0], c[1], c[2]]).fold(0f32, f32::max);
    tf.decode(top as f64) as f32
}
fn drawn(space: &str, pic: &Pic, fx: Option<pn_model::Effect>) -> Pic {
    let mut s = Setup::space(W as u32, H as u32, space);
    s.p.color.output = space.into();
    s.p.color.peak_nits = if space == "rec709" { 100.0 } else { 1000.0 };
    s.clip.fx = fx.into_iter().collect();
    let (p, q) = s.build();
    let f = frame_rgba(pic);
    render_at(&p, &q, Time::SECOND, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
}
#[test]
fn peaks() {
    deep();
    let mut bad = vec![];
    // what SDR does is the measure of those that add light
    let mut sdr: std::collections::HashMap<(bool, &str), f32> = Default::default();
    for id in ["rec709", "pq", "hlg"] {
        let (space, flat) = out(id);
        let tf = pn_color::find_space(space).unwrap().space.tf;
        let white = tf.encode(1.0) as f32;
        for textured in [false, true] {
            let pic = picture(flat, textured);
            let plain = drawn(space, &pic, None);
            let base = peak(space, &plain);
            // (style transfer asks for a model that a person brings)
            for s in schemas::VIDEO_FX.iter().filter(|s| s.id != "style_transfer") {
                let shown = drawn(space, &pic, Some(effect(s.id, json!({}))));
                let a = peak(space, &shown);
                let r = a / base.max(1e-6);
                println!("PEAK {space:6} {} {:22} {r:.3}", if textured { "texture" } else { "flat   " }, s.id);
                if id == "rec709" {
                    sdr.insert((textured, s.id), r);
                }
                let name = format!("{space} {} {} x{r:.2}", if textured { "texture" } else { "flat" }, s.id);
                let code = |p: &Pic| p.px.iter().flat_map(|c| [c[0], c[1], c[2]]).fold(0f32, f32::max);
                let limit = match s.id {
                    // the nearest of the levels: up to half of the distance between two
                    "posterize" => {
                        let levels = 6.0;
                        let span = if id == "rec709" { 1.0 } else { (white * 1.25).min(1.0) };
                        if code(&shown) > code(&plain) + span / (levels - 1.0) * 0.5 + 0.01 {
                            bad.push(format!("{name} (more than half a level)"));
                        }
                        continue;
                    }
                    _ if PAINTS.contains(&s.id) => (tf.decode(white as f64) as f32 / base.max(1e-6)).max(1.0) * 1.02,
                    _ if RESAMPLED.contains(&s.id) => 1.06,
                    _ if ADDS.iter().any(|x| x.0 == s.id) && id != "rec709" => sdr[&(textured, s.id)].max(1.02) * 1.25,
                    _ if ADDS.iter().any(|x| x.0 == s.id) => continue,
                    _ => 1.02,
                };
                if r > limit {
                    bad.push(format!("{name}, {limit:.2} allowed"))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// What the transition makes of it: the same.
#[test]
fn a_glitch_moves_light_and_adds_none() {
    for id in ["rec709", "pq", "hlg"] {
        let (space, flat) = out(id);
        for textured in [false, true] {
            let pic = picture(flat, textured);
            let base = peak(space, &drawn(space, &pic, None));
            for amount in [30, 100] {
                let a = peak(space, &drawn(space, &pic, Some(effect("glitch", json!({"amount": amount, "noise": 100})))));
                assert!(a <= base * 1.02, "{space} amount {amount} textured {textured}: {a} of {base}");
            }
        }
    }
}
