//! Every video effect: renders without fault at any size and setting, neutral settings change nothing, previews match the final size,
//! results repeat, transparent edges keep their colour. Numeric checks of what each effect promises.
mod common;
use common::*;
use pn_base::*;
use pn_model::params::ParamType;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};

fn build(w: u32, h: u32, fx: Vec<Effect>) -> (ProjectRef, SequenceRef) {
    let mut s = Setup::new(w, h);
    s.clip.fx = fx;
    s.build()
}
fn shot_of(f: &pn_media::FrameRef, w: u32, h: u32, fx: Vec<Effect>, t: f64, o: &RenderOpts) -> (Pic, RenderInfo) {
    let (p, s) = build(w, h, fx);
    let f = f.clone();
    render_info(&Plan::build(&p, &s, s.rate.snap_down(Time::from_secs(t)), o), &move |_: &Need| Some(f.clone()))
}
fn shot(sc: Scene, w: u32, h: u32, fx: Vec<Effect>, t: f64, o: &RenderOpts) -> Pic {
    let (p, i) = shot_of(&scene_frame(sc, w as usize, h as usize), w, h, fx, t, o);
    assert!(i.complete && i.warnings.iter().all(|w| asks(w)), "{:?}", i.warnings);
    p
}
/// Settings with which an effect does something worth testing.
fn active(id: &str) -> Value {
    match id {
        "deband" => json!({"strength": 100, "match_grain": 100}),
        "lens_distortion" => json!({"amount": 30, "edge_amount": -10}),
        "corner_pin" => {
            json!({"top_left": [0.1, 0.12], "top_right": [0.85, 0.02], "bottom_left": [0.04, 0.9], "bottom_right": [0.95, 0.8]})
        }
        "color_space_transform" => json!({"in_space": "rec709", "out_space": "slog3-sgamut3cine"}),
        "lut" => json!({"path": "builtin:teal_orange"}),
        "ocio" => json!({"mode": "cdl", "slope": [1.2, 1.0, 0.8], "saturation": 0.7}),
        "luma_key" => json!({"low": 0.2}),
        "noise_reduction" => json!({"frames": 0}),
        "old_film" => json!({"burns": 50}),
        "beauty" => json!({"amount": 80}),
        "chromatic_correction" => json!({"red": 4, "blue": -5, "purple": 60}),
        "matte_tools" => json!({"grow": -6, "blur": 6, "despill": 50}),
        "color_compress" => json!({"hue": 80, "saturation": 40}),
        "glitch" => json!({"mosh": 40}),
        "light_rays" => json!({"shimmer": 40}),
        "haze" => json!({"turbulence": 50, "speed": 1}),
        "focus" => json!({"by": "distance", "distance": 0.1}),
        "pin_warp" => json!({"to1": [0.3, 0.22], "to4": [0.7, 0.8]}),
        // (an edge of a light sky over nothing is mixed as codes are, and weighs more the larger a pixel is: here nothing is bare)
        "curve_warp" => json!({"top_a": [0.33, 0.1], "top_b": [0.66, 0.1], "left_a": [0.06, 0.33], "edge": "mirror"}),
        _ => found_active(id).unwrap_or(json!({})),
    }
}
/// Clip properties.
fn place(c: &mut Clip, v: Value) {
    for (k, x) in v.as_object().unwrap() {
        c.video.set_json(schemas::clip_video(), k, x, None).unwrap()
    }
}
/// A picture that suits the effect.
fn stage(id: &str) -> Scene {
    match id {
        "glow" | "halation" | "light_rays" | "lens_blur" | "luma_key" | "diffusion" | "optics_diffraction" | "optics_reflections" => Scene::Night,
        "chroma_key" => Scene::Green,
        "haze" | "pin_warp" | "curve_warp" => Scene::Vista,
        "noise_reduction" => Scene::Noisy,
        "lens_distortion" | "corner_pin" | "warp" | "vignette" | "deband" | "dehaze" | "sky_gradient" => Scene::Vista,
        _ => Scene::Portrait,
    }
}
/// Settings with which an effect must not change anything.
fn neutral(id: &str) -> Option<Value> {
    Some(match id {
        "gaussian_blur" | "box_blur" | "tilt_shift" => json!({"radius": 0}),
        "directional_blur" => json!({"length": 0}),
        "radial_blur"
        | "zoom_blur"
        | "soft_focus"
        | "sharpen"
        | "unsharp_mask"
        | "film_grain"
        | "vignette"
        | "tint"
        | "glitch"
        | "dehaze"
        | "chromatic_aberration" => json!({"amount": 0}),
        "lens_blur" => json!({"radius": 0, "boost": 0}),
        "split_tone" | "diffusion" => json!({"strength": 0}),
        "monochrome" => json!({"amount": 0}),
        "color_compress" => json!({"hue": 0, "saturation": 0, "luminance": 0}),
        "clarity" => json!({"clarity": 0}),
        "vhs" => json!({"noise": 0, "tracking": 0, "bleed": 0, "softness": 0, "lines": 0, "jitter": 0}),
        "lens_flare" => json!({"intensity": 0}),
        "inner_shadow" => json!({"opacity": 0}),
        "bevel" => json!({"strength": 0}),
        "matte_tools" | "chromatic_correction" => json!({}),
        "mosaic" => json!({"size": 1}),
        "glow" | "halation" | "light_rays" => json!({"intensity": 0}),
        "sky_gradient" | "scanlines" | "drop_shadow" => json!({"opacity": 0}),
        "film_look" => json!({"strength": 0, "halation": 0, "grain": 0}),
        "old_film" => json!({"dust": 0, "scratches": 0, "flicker": 0, "jitter": 0, "burns": 0, "sepia": 0, "grain": 0, "vignette": 0}),
        // (a picture that fills the frame has no background)
        "lens_distortion" | "corner_pin" | "color_space_transform" | "lut" | "background_fill" => json!({}),
        "ocio" => json!({"mode": "cdl"}),
        "gamut_compress" => json!({"threshold": [0.999, 0.999, 0.999], "limit": [1.001, 1.001, 1.001]}),
        "camera_shake" => json!({"amount": 0, "rotation": 0, "zoom": 0}),
        "warp" => json!({"amount": 0}),
        "deband" => json!({"strength": 0, "grain": 0}),
        "noise_reduction" => json!({"luma": 0, "chroma": 0, "frames": 0}),
        "flicker_removal" => json!({"strength": 0}),
        "beauty" => json!({"amount": 0, "brighten": 0}),
        "chroma_key" => json!({"view": "source"}),
        "luma_key" => json!({"low": 0, "high": 1, "low_soft": 0, "high_soft": 0}),
        "shape_mask" => json!({"shape": "rectangle", "size": [4, 4], "feather": 0}),
        // (without outlines nothing is outside of them)
        "mask" => json!({}),
        "vector_blur" => json!({"shutter": 0}),
        "border" => json!({"width": 0}),
        "depth" => json!({"view": "matte"}),
        "focus" => json!({"deep": 100, "by": "distance", "distance": 0.5}),
        "haze" => json!({"density": 0}),
        "emboss" => json!({"mode": "color", "strength": 0}),
        "prism" => json!({"distance": 0}),
        "dither" => json!({"strength": 0}),
        "echo" => json!({"decay": 0}),
        "stop_motion" => json!({"hold": 1}),
        "smear" | "time_displace" => json!({"frames": 1}),
        "pin_warp" | "curve_warp" => json!({}),
        "detail_recovery" | "motion_deblur" => json!({"amount": 0}),
        "dust" => json!({"find": false}),
        // (no pixels, no outline, no frame, nothing that is followed, nothing asked for)
        "dead_pixels" | "patch" | "retouch" | "repair_frame" | "remove" | "surface" | "face" | "face_age" => json!({}),
        "relight" => json!({"type1": "off"}),
        "optics_diffraction" | "optics_reflections" => json!({"amount": 0}),
        "sky" => json!({"shrink": 60, "feather": 0, "edges": 0, "relight": 0, "mix": 0}),
        // these always change the picture
        "edge_detect" | "posterize" | "mirror" | "invert" | "kaleidoscope" | "threshold" | "jpeg_damage" | "pencil" | "watercolor" | "abstraction" | "halftone" | "negative" => return None,
        _ => panic!("no neutral settings for {id}"),
    })
}
/// One settings object: every number from `pick(min, max, slider min, slider max, component)`.
fn settings(s: &'static pn_model::params::ParamSchema, mut pick: impl FnMut(f32, f32, f32, f32) -> f32) -> Value {
    let mut o = serde_json::Map::new();
    for d in s.defs.iter().filter(|d| d.id != "mix") {
        let mut n = |_| {
            let v = pick(d.min, d.max, d.smin, d.smax);
            json!(if d.ty.discrete() { v.round() } else { v })
        };
        let v = match d.ty {
            ParamType::Str => continue,
            ParamType::Bool => json!(pick(0.0, 1.0, 0.0, 1.0) > 0.5),
            ParamType::Choice => json!(d.choices[(pick(0.0, 0.999, 0.0, 0.999) * d.choices.len() as f32) as usize % d.choices.len()]),
            ParamType::Color => json!([pick(0.0, 1.0, 0.0, 1.0), pick(0.0, 1.0, 0.0, 1.0), pick(0.0, 1.0, 0.0, 1.0), 1.0]),
            _ if d.ty.comps() > 1 => Value::Array((0..d.ty.comps()).map(&mut n).collect()),
            _ => n(0),
        };
        o.insert(d.id.into(), v);
    }
    Value::Object(o)
}
/// Small deterministic random numbers.
struct Rng(u32);
impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.0 >> 8) as f32 / (1 << 24) as f32
    }
}
/// Finite, coverage within 0..1, no colour without coverage except added light.
fn sane(what: &str, p: &Pic) {
    for (i, c) in p.px.iter().enumerate() {
        let ok = c.iter().all(|v| v.is_finite() && v.abs() < 1e4) && (-1e-3..=1.001).contains(&c[3]);
        assert!(ok, "{what}: {c:?} at {},{}", i % p.w, i / p.w);
    }
}

/// Every effect that can do something here: style transfer asks for a model that a person brings (commands/b_raw7_style).
fn all() -> impl Iterator<Item = &'static pn_model::params::ParamSchema> {
    schemas::VIDEO_FX.iter().filter(|s| s.id != "style_transfer")
}
#[test]
fn any_size_any_setting() {
    let o = |w, h, q| RenderOpts { transparent: true, quality: q, ..RenderOpts::new(w, h) };
    deep();
    for s in all() {
        let mut r = Rng(hash64(s.id.as_bytes(), 1) as u32);
        let mut sets = vec![active(s.id), settings(s, |lo, _, _, _| lo), settings(s, |_, hi, _, _| hi)];
        sets.push(settings(s, |_, _, a, b| a + (b - a) * r.next()));
        sets.push(settings(s, |a, b, _, _| a + (b - a) * r.next()));
        for (i, v) in sets.iter().enumerate() {
            let (w, h, q) = [(64, 36, Quality::Draft), (333, 187, Quality::Normal), (480, 270, Quality::High)][i % 3];
            let f = scene_frame(stage(s.id), 480, 270);
            let mut setup = Setup::new(480, 270);
            setup.clip.fx = vec![effect(s.id, v.clone())];
            // a small rotated picture with transparent surroundings, and one that covers the frame
            if i != 1 {
                place(&mut setup.clip, json!({"zoom": [0.6, 0.6], "rotation": 15}));
            }
            let (p, q_) = setup.build();
            let (img, info) = render_info(&Plan::build(&p, &q_, Time::from_secs(1.0), &o(w, h, q)), &move |_: &Need| Some(f.clone()));
            let what = format!("{} {v}", s.id);
            assert!(info.warnings.iter().all(|w| asks(w)), "{what}: {:?}", info.warnings);
            sane(&what, &img);
        }
    }
}
#[test]
fn neutral_settings_change_nothing() {
    deep();
    let (w, h) = (480, 270);
    for s in all() {
        let sc = stage(s.id);
        let plain = shot(sc, w, h, vec![], 1.0, &opts(w, h));
        let mut mixed = active(s.id);
        mixed["mix"] = json!(0);
        assert_eq!(max_diff(&shot(sc, w, h, vec![effect(s.id, mixed)], 1.0, &opts(w, h)), &plain), 0.0, "{} at mix 0", s.id);
        if let Some(v) = neutral(s.id) {
            let d = max_diff(&shot(sc, w, h, vec![effect(s.id, v.clone())], 1.0, &opts(w, h)), &plain);
            assert!(d <= 1.0 / 1023.0, "{} {v}: {d}", s.id);
        }
    }
}
#[test]
fn half_mix_is_the_mean() {
    let (w, h) = (240, 135);
    let plain = shot(Scene::Portrait, w, h, vec![], 1.0, &opts(w, h));
    for id in ["invert", "gaussian_blur", "glow", "edge_detect"] {
        let full = shot(Scene::Portrait, w, h, vec![effect(id, json!({}))], 1.0, &opts(w, h));
        let half = shot(Scene::Portrait, w, h, vec![effect(id, json!({"mix": 50}))], 1.0, &opts(w, h));
        let mean = Pic {
            w: full.w,
            h: full.h,
            px: full.px.iter().zip(&plain.px).map(|(a, b)| std::array::from_fn(|c| (a[c] + b[c]) * 0.5)).collect(),
        };
        assert!(max_diff(&half, &mean) < 2e-3, "{id}: {}", max_diff(&half, &mean));
    }
}
#[test]
fn the_same_frame_every_time() {
    deep();
    let (w, h) = (320, 180);
    for s in all() {
        let fx = || vec![effect(s.id, active(s.id))];
        let a = shot(stage(s.id), w, h, fx(), 1.0, &opts(w, h));
        let other = shot(stage(s.id), w, h, fx(), 2.0, &opts(w, h));
        let b = shot(stage(s.id), w, h, fx(), 1.0, &opts(w, h));
        assert!(a.px == b.px, "{} is not repeatable", s.id);
        let animates = s.flags & schemas::fx_flags::ANIMATES != 0 && s.id != "warp" && s.id != "scanlines";
        assert_eq!(a.px != other.px, animates, "{}: changes over time", s.id);
    }
}
/// Previews of any size against the final picture reduced to it. At the small default size details are thinner than a preview pixel; with
/// POUNCE_FULL=1 (4K against 1080p) everything has to match.
#[test]
fn previews_match_the_final_size() {
    deep();
    // sizes whose halves, thirds and quarters are whole
    let full = std::env::var_os("POUNCE_FULL").is_some();
    let (w, h) = if full { (3840u32, 2160) } else { (1152, 648) };
    let mut bad = vec![];
    let mut floors: std::collections::HashMap<(Scene, u32), f64> = Default::default();
    for s in all() {
        let sc = stage(s.id);
        let f = scene_frame(sc, w as usize, h as usize);
        let fx = || vec![effect(s.id, active(s.id))];
        // what is drawn along the edge of a picture is looked at inside of the frame: at its border the reference goes on with the last texel
        let at = |o: &RenderOpts| match s.id {
            "bevel" | "inner_shadow" => {
                let mut setup = Setup::new(w, h);
                setup.clip.fx = fx();
                place(&mut setup.clip, json!({"zoom": [0.7, 0.7]}));
                let (p, q) = setup.build();
                let f = f.clone();
                render_info(&Plan::build(&p, &q, q.rate.snap_down(Time::from_secs(1.0)), o), &move |_: &Need| Some(f.clone())).0
            }
            _ => shot_of(&f, w, h, fx(), 1.0, o).0,
        };
        let big = at(&opts(w, h));
        for (a, b) in [(3, 4), (1, 2), (1, 3)] {
            let (pw, ph) = (w * a / b, h * a / b);
            let small = at(&opts(pw, ph));
            // the full-size result reduced by the book: nothing of it comes from the renderer
            let want = big.resampled(pw as usize, ph as usize);
            let (db, (dx, dy)) = (psnr(&want, &small), displacement(&want, &small));
            // how far the plain picture of this scene and size is from the same reference: no effect can be nearer
            let floor = *floors.entry((sc, pw)).or_insert_with(|| {
                let (full, part) = (shot_of(&f, w, h, vec![], 1.0, &opts(w, h)).0, shot_of(&f, w, h, vec![], 1.0, &opts(pw, ph)).0);
                psnr(&full.resampled(pw as usize, ph as usize), &part)
            });
            println!(
                "PREV {:24} {a}/{b} {db:5.1} dB, plain {floor:5.1}, light {:+.2}, offset {:+.2}, moved {:.3}",
                s.id,
                light_offset(&want, &small),
                median_offset(&want, &small),
                dx.hypot(dy)
            );
            // 36 dB, unless the plain picture is not that near itself (small lamps): then what the effect adds to its error is judged. These are the plain
            // picture's own floor, measured beside it: a limit is never lowered without that measurement (`floor`, or a planted error that it still sees).
            let least = match s.id {
                // these draw lines and steps of their own, finer than the pixels of a preview: the final draws them thinner, not the same
                "edge_detect" => {
                    if full {
                        29.0
                    } else {
                        18.5
                    }
                }
                "border" => {
                    if full {
                        34.5
                    } else {
                        31.0
                    }
                }
                "posterize" => {
                    if full {
                        38.0
                    } else {
                        35.5
                    }
                }
                // lines of hatching and dots of a few pixels: each is drawn thinner or weaker than a pixel of a preview can be, never at another place. (A
                // pattern that does not shrink with the preview, planted, is seen: pencil 17 and 19 dB at three quarters and a half, halftone 10, dither 12)
                // (the lines of its mesh, the same: lines that do not get thinner with the preview, planted, are seen: 29.5 and 26.2 dB at a half and a third)
                "surface" => 31.5,
                "pencil" => 25.5,
                "halftone" => 19.5,
                "dither" => 18.5,
                // two tones: what the final divides into finer parts is one or the other here
                "threshold" => {
                    if full {
                        30.0
                    } else {
                        27.0
                    }
                }
                "scanlines" => {
                    if full {
                        38.0
                    } else {
                        34.0
                    }
                }
                // (densities are stops: what is a little off in the dark of a film is more in the scene)
                "negative" => {
                    if full {
                        33.0
                    } else {
                        30.0
                    }
                }
                _ if full => 38.0f64.min(floor - 3.0),
                _ => 36.0f64.min(floor - 3.5),
            };
            // (an edge that is lit on one side and dark on the other reads as a shift: `b_fx` has its places against their formula at both sizes)
            let moved = if s.id == "bevel" { 0.0 } else { dx.hypot(dy) };
            if db < least || moved > 0.15 {
                bad.push(format!("{} {a}/{b} {db:.1} dB of {least:.1}, moved {moved:.3} px", s.id))
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// A picture of one colour keeps it wherever it is partly transparent: no dark or bright fringes.
#[test]
fn transparent_edges_keep_their_colour() {
    let (w, h) = (480u32, 270u32);
    let color = [0.75f32, 0.45, 0.25];
    let mut bad = vec![];
    let f = frame(&Pic::from_fn(w as usize, h as usize, |_, _, _, _| [color[0], color[1], color[2], 1.0]));
    for id in [
        "gaussian_blur",
        "directional_blur",
        "radial_blur",
        "zoom_blur",
        "lens_blur",
        "tilt_shift",
        "sharpen",
        "unsharp_mask",
        "mosaic",
        "lens_distortion",
        "corner_pin",
        "camera_shake",
        "warp",
        "mirror",
        "kaleidoscope",
        "deband",
        "noise_reduction",
        "luma_key",
        "shape_mask",
        "beauty",
        "clarity",
        "diffusion",
        "matte_tools",
        "chromatic_correction",
    ] {
        let mut s = Setup::new(w, h);
        let mut v = active(id);
        match id {
            "lens_blur" => v["boost"] = json!(0),
            "deband" => v["grain"] = json!(0),
            "beauty" => v["brighten"] = json!(0),
            _ => {}
        }
        s.clip.fx = vec![effect(id, v)];
        place(&mut s.clip, json!({"zoom": [0.5, 0.5], "rotation": 20}));
        let (p, q) = s.build();
        let f = f.clone();
        let o = RenderOpts { transparent: true, ..opts(w, h) };
        let img = render_at(&p, &q, Time::from_secs(1.0), &o, &move |_: &Need| Some(f.clone()));
        let (mut worst, mut edges) = (0f32, 0);
        for c in img.px.iter().filter(|c| c[3] > 0.04) {
            edges += (c[3] < 0.96) as u32;
            for k in 0..3 {
                worst = worst.max((c[k] / c[3] - color[k]).abs())
            }
        }
        if edges <= 30 || worst >= 0.02 {
            bad.push(format!("{id}: colour off by {worst} ({edges} edge pixels)"))
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
/// Contact sheets to look at.
fn sheet(name: &str, cols: usize, tiles: &[(Scene, &str, Value)]) {
    let (w, h) = (1440u32, 810u32);
    let tw = 1440 / cols;
    let mut s = Sheet::new(cols, tw, tw * 9 / 16);
    for (sc, id, v) in tiles {
        let fx = if id.is_empty() { vec![] } else { vec![effect(id, v.clone())] };
        let img = shot(*sc, w, h, fx, 13.0 / 24.0, &opts(w, h));
        s.add(format!("{id} {}", if v.as_object().is_none_or(|o| o.is_empty()) { String::new() } else { v.to_string() }), &img);
    }
    println!("{}", s.save(name).display());
}
#[test]
#[ignore = "contact sheets"]
fn sheets() {
    use Scene::*;
    deep();
    sheet(
        "fx_depth",
        2,
        &[
            (Portrait, "depth", json!({})),
            (Vista, "depth", json!({"view": "matte", "far": 0.5, "soft": 0.2})),
            (Portrait, "focus", json!({"by": "distance", "distance": 0.1, "aperture": 1.4})),
            (Portrait, "focus", json!({"by": "distance", "distance": 1.0, "aperture": 1.4, "blades": 6, "curvature": 0})),
            (Night, "focus", json!({"by": "distance", "distance": 0.3, "aperture": 1.0, "boost": 80, "threshold": 0.5})),
            (Vista, "haze", json!({"density": 150, "halo": 60})),
            (Vista, "haze", json!({"density": 120, "height": 0.3, "falloff": 40, "turbulence": 80})),
            (Vista, "haze", json!({"density": 80, "light": [0.72, 0.36], "scatter": 100, "rays": 100})),
        ],
    );
    sheet(
        "fx_art",
        2,
        &[
            (Vista, "pencil", json!({})),
            (Portrait, "pencil", json!({"shade": 100, "spacing": 12})),
            (Vista, "watercolor", json!({})),
            (Portrait, "watercolor", json!({"radius": 20, "edges": 80, "wet": 60, "paper": 80})),
            (Vista, "abstraction", json!({})),
            (Vista, "halftone", json!({"size": 14, "mode": "cmyk"})),
            (Vista, "dither", json!({"levels": 3, "size": 6})),
            (Vista, "emboss", json!({"mode": "color", "strength": 200})),
            (Vista, "curve_warp", json!({"top_a": [0.33, 0.2], "top_b": [0.66, 0.2], "left_a": [0.15, 0.33]})),
            (Vista, "pin_warp", json!({"to1": [0.35, 0.2], "to4": [0.6, 0.8]})),
        ],
    );
    let film = |i: i32| (Vista, "film_look", json!({"stock": i, "grain": 0, "halation": 0}));
    sheet(
        "film_look",
        3,
        &[
            (Vista, "", json!({})),
            film(0),
            film(1),
            film(2),
            film(3),
            film(4),
            film(5),
            film(6),
            film(7),
            (Portrait, "", json!({})),
            (Portrait, "film_look", json!({})),
            (Portrait, "film_look", json!({"stock": 4})),
        ],
    );
    sheet(
        "fx_blur_a",
        2,
        &[
            (Chart, "gaussian_blur", json!({"radius": 8})),
            (Chart, "gaussian_blur", json!({"radius": 120, "axis": "horizontal"})),
            (Chart, "directional_blur", json!({"angle": 30, "length": 120})),
            (Chart, "radial_blur", json!({"amount": 25})),
            (Chart, "zoom_blur", json!({"amount": 60})),
            (Vista, "tilt_shift", json!({"angle": -20, "radius": 60, "width": 0.05})),
        ],
    );
    sheet(
        "fx_blur_b",
        2,
        &[
            (Night, "", json!({})),
            (Night, "lens_blur", json!({"radius": 24, "boost": 60})),
            (Night, "lens_blur", json!({"radius": 48, "blades": 6, "curvature": 0, "boost": 100, "threshold": 0.5})),
            (Night, "lens_blur", json!({"radius": 40, "blades": 5, "curvature": 30, "boost": 100, "anamorphic": 2})),
            (Portrait, "soft_focus", json!({"amount": 80})),
            (Portrait, "unsharp_mask", json!({"amount": 200, "radius": 4})),
        ],
    );
    sheet(
        "fx_light_a",
        2,
        &[
            (Night, "glow", json!({})),
            (Night, "glow", json!({"threshold": 0.4, "radius": 160, "intensity": 250})),
            (Night, "halation", json!({})),
            (Night, "halation", json!({"intensity": 150, "radius": 60})),
            (Vista, "glow", json!({"threshold": 0.5, "radius": 200, "intensity": 120, "color": [1.0, 0.7, 0.4, 1.0]})),
            (Vista, "glow", json!({"threshold": 0.3, "radius": 100, "intensity": 100, "blend": "soft_light"})),
        ],
    );
    sheet(
        "fx_light_b",
        2,
        &[
            (Night, "light_rays", json!({})),
            (Vista, "light_rays", json!({"center": [0.72, 0.36], "length": 80, "threshold": 0.5, "intensity": 150})),
            (Vista, "sky_gradient", json!({})),
            (
                Vista,
                "sky_gradient",
                json!({"color": [1.0, 0.4, 0.2, 1.0], "blend": "soft_light", "opacity": 80, "angle": 15, "exposure": -1}),
            ),
            (
                Portrait,
                "light_rays",
                json!({"center": [0.8, 0.1], "length": 70, "threshold": 0.3, "intensity": 200, "color": [1.0, 0.8, 0.5, 1.0]}),
            ),
            (Chart, "halation", json!({"intensity": 100, "radius": 40})),
        ],
    );
    sheet(
        "fx_film",
        2,
        &[
            (Portrait, "film_grain", json!({"amount": 60})),
            (Portrait, "film_grain", json!({"amount": 100, "size": 4, "saturation": 100})),
            (Vista, "vignette", json!({"amount": 80})),
            (Chart, "vignette", json!({"amount": 100, "roundness": -100, "size": 40, "feather": 20})),
            (Portrait, "old_film", json!({})),
            (Vista, "old_film", json!({"burns": 100, "dust": 100, "scratches": 100, "sepia": 100, "seed": 3})),
        ],
    );
    sheet(
        "fx_stylize_a",
        2,
        &[
            (Portrait, "mosaic", json!({"shape": "hexagon", "size": 20})),
            (Portrait, "mosaic", json!({"shape": "triangle", "region": "ellipse", "region_size": [0.12, 0.2], "center": [0.5, 0.4]})),
            (Portrait, "mosaic", json!({"shape": "dot", "size": 12})),
            (Portrait, "edge_detect", json!({"style": "sketch", "color": [0.1, 0.1, 0.1, 1.0], "background": [0.95, 0.93, 0.88, 1.0]})),
            (Portrait, "edge_detect", json!({"style": "neon"})),
            (Portrait, "edge_detect", json!({"style": "outline", "color": [0.0, 0.0, 0.0, 1.0]})),
        ],
    );
    sheet(
        "fx_stylize_b",
        2,
        &[
            (Portrait, "posterize", json!({"levels": 5, "mode": "luma"})),
            (Portrait, "posterize", json!({"levels": 5, "softness": 60})),
            (Portrait, "glitch", json!({"amount": 80})),
            (Chart, "glitch", json!({"amount": 100, "noise": 60, "shift": 40})),
            (Vista, "scanlines", json!({"spacing": 8, "opacity": 70})),
            (Vista, "kaleidoscope", json!({"segments": 8, "angle": 15})),
        ],
    );
    sheet(
        "fx_stylize_c",
        2,
        &[
            (Portrait, "mirror", json!({"mode": "quad", "angle": 20})),
            (Vista, "mirror", json!({"mode": "top_to_bottom"})),
            (Portrait, "tint", json!({"shadows": [0.05, 0.1, 0.35, 1.0], "highlights": [1.0, 0.9, 0.6, 1.0]})),
            (Portrait, "tint", json!({"shadows": [0.05, 0.1, 0.35, 1.0], "highlights": [1.0, 0.9, 0.6, 1.0], "preserve": 1, "amount": 60})),
            (Portrait, "invert", json!({"channel": "luma"})),
            (Chart, "chromatic_aberration", json!({"amount": 20, "mode": "linear", "angle": 45})),
        ],
    );
    sheet(
        "fx_distort_a",
        2,
        &[
            (Chart, "lens_distortion", json!({"amount": -50, "edge": "mirror"})),
            (Chart, "lens_distortion", json!({"amount": 30, "edge_amount": 40})),
            (Chart, "warp", json!({"type": "ripple", "amount": 40})),
            (Chart, "warp", json!({"type": "wave", "amount": 40})),
            (Chart, "warp", json!({"type": "pinch", "amount": 60})),
            (Chart, "warp", json!({"type": "fisheye", "amount": 80, "radius": 0.6})),
        ],
    );
    sheet(
        "fx_distort_b",
        2,
        &[
            (Chart, "camera_shake", json!({"amount": 60, "rotation": 6, "motion_blur": 100, "edge": "transparent"})),
            (Chart, "corner_pin", active("corner_pin")),
            (Chart, "warp", json!({"type": "twirl", "amount": 100})),
            (Chart, "chromatic_aberration", json!({"amount": 20})),
            (Portrait, "border", json!({"width": 20, "position": "inside", "radius": 80, "color": [1.0, 0.8, 0.2, 1.0]})),
            (Portrait, "shape_mask", json!({"shape": "heart", "size": [0.3, 0.35], "feather": 4})),
        ],
    );
    sheet(
        "fx_matte",
        2,
        &[
            (Green, "", json!({})),
            (Green, "chroma_key", json!({})),
            (Green, "chroma_key", json!({"view": "matte"})),
            (Green, "chroma_key", json!({"despill": 0})),
            (Green, "chroma_key", json!({"despill": 100, "tolerance": 50, "softness": 40})),
            (Green, "chroma_key", json!({"shadows": 100})),
        ],
    );
    sheet(
        "fx_restore",
        2,
        &[
            (Noisy, "", json!({})),
            (Noisy, "noise_reduction", json!({"frames": 0, "luma": 60, "chroma": 60})),
            (Portrait, "beauty", json!({"amount": 80})),
            (Portrait, "beauty", json!({"amount": 80, "show_mask": 1})),
            (Vista, "dehaze", json!({"amount": 80})),
            (Vista, "dehaze", json!({"amount": -60})),
        ],
    );
}
