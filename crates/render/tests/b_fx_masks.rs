//! Effects limited by qualifiers and by masks of people and things (fx-masking), background defocus by a person's mask (fx-lens-blur), skin smoothing in a
//! face (fx-beauty): an effect as a node of a grade, with a key wire or a window.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use pn_vision::mask::{self, Mask, MaskTrack, Subject};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;

const W: u32 = 640;
const H: u32 = 360;
const MEDIA: u64 = 0x1234_5678_9abc_def1;
const KEY: Id = 901;
const FX: Id = 902;
/// A disc that moves: middle in frame `i`, normalized; radius in picture heights.
fn center(i: i64) -> [f64; 2] {
    [0.35 + 0.01 * i as f64, 0.45 + 0.004 * i as f64]
}
const R: f64 = 0.2;
fn disc(name: &str) -> Outline {
    set_cache_dir(Some(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/scratch/vision/b_fx_masks")));
    let (w, h) = (320u32, 180u32);
    let mut t = MaskTrack::new(MEDIA, 0, Subject::Objects, 1, 0, w, h);
    for i in 0..30 {
        let c = center(i);
        let v = (0..w * h)
            .map(|k| {
                let (x, y) = (((k % w) as f64 + 0.5) / h as f64, ((k / w) as f64 + 0.5) / h as f64);
                (((R - (x - c[0] * 16.0 / 9.0).hypot(y - c[1])) * h as f64 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8
            })
            .collect();
        t.push(&Mask { w, h, v });
    }
    let o = Outline { of: OutlineOf::Objects, frame: hash64(name.as_bytes(), std::process::id() as u64) as i64 & 0xffff_ffff, first: 0, last: 34, size: 320, ..Default::default() };
    t.keep(&o).unwrap();
    o
}
/// The scene with an effect as a node. `limit`: what limits it.
fn shot(sc: Scene, fx: Option<(&str, Value)>, limit: impl Fn(&mut Node, &mut Grade), i: i64) -> Pic {
    let mut s = Setup::new(W, H);
    let m = s.clip.media;
    Arc::make_mut(s.p.media.get_mut(&m).unwrap()).info.fingerprint = MEDIA;
    s.p.color.defaults.mode = PipelineMode::Bypass;
    if let Some((kind, v)) = fx {
        let e = effect(kind, v);
        let mut g = Grade::default();
        let mut n = Node { id: FX, kind: NodeType::Fx, inputs: vec![0], fx: kind.into(), params: e.params, ..Default::default() };
        limit(&mut n, &mut g);
        g.nodes.push(n);
        g.output = FX;
        s.clip.grade = Some(Arc::new(g));
    }
    let (p, q) = s.build();
    let pic = scene(sc, W as usize, H as usize);
    let rate = q.rate;
    render_at(&p, &q, rate.from_frame(i), &opts(W, H), &move |n: &Need| Some(frame_idx(&pic, rate.to_frame(n.about()))))
}
fn far(a: V4, b: V4) -> f32 {
    (0..3).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}
fn window(n: &mut Node, o: &Outline, invert: bool) {
    let mut w = Window { id: 700, kind: WindowType::Matte, outline: Some(o.clone()), invert, ..Default::default() };
    w.params.set(schemas::window(), "softness", [0.0; 4], None).unwrap();
    n.windows.push(w)
}
#[test]
fn effects_stay_in_what_moves() {
    let o = disc("moves");
    let none = |_: &mut Node, _: &mut Grade| {};
    for (kind, v) in [("mosaic", json!({"size": 60})), ("gaussian_blur", json!({"radius": 60})), ("invert", json!({})), ("beauty", json!({"amount": 100, "brighten": 60})), ("vhs", json!({})), ("glow", json!({"threshold": 0.2}))] {
        for invert in [false, true] {
            for i in [0, 14, 28] {
                let (bare, full) = (shot(Scene::Portrait, None, none, i), shot(Scene::Portrait, Some((kind, v.clone())), none, i));
                let part = shot(Scene::Portrait, Some((kind, v.clone())), |n, _| window(n, &o, invert), i);
                let c = center(i);
                let (mut outside, mut inside) = (0f32, 0f32);
                for y in 0..H as usize {
                    for x in 0..W as usize {
                        let d = ((x as f64 + 0.5) / H as f64 - c[0] * 16.0 / 9.0).hypot((y as f64 + 0.5) / H as f64 - c[1]);
                        // (the mask is half of the size: its edge is three pixels wide)
                        if (d > R + 0.015) != invert && (d - R).abs() > 0.015 {
                            outside = outside.max(far(part.at(x, y), bare.at(x, y)))
                        } else if (d - R).abs() > 0.015 {
                            inside = inside.max(far(part.at(x, y), full.at(x, y)))
                        }
                    }
                }
                assert!(outside < 1.0 / 1023.0 && inside < 3e-3, "{kind}, inverted {invert}, frame {i}: {outside} outside, {inside} inside");
            }
        }
    }
    let _ = std::fs::remove_file(mask::file(MEDIA, 0, &o));
}
/// A person stays sharp, what is behind is out of focus as the lens has it: the disc of the aperture.
#[test]
fn a_background_is_out_of_focus_behind_a_mask() {
    let o = disc("behind");
    let v = json!({"radius": 48, "blades": 6, "boost": 0});
    let none = |_: &mut Node, _: &mut Grade| {};
    let (bare, full) = (shot(Scene::Vista, None, none, 10), shot(Scene::Vista, Some(("lens_blur", v.clone())), none, 10));
    let part = shot(Scene::Vista, Some(("lens_blur", v)), |n, _| window(n, &o, true), 10);
    let c = center(10);
    let (mut sharp, mut soft, mut n) = (0f32, 0f32, 0);
    for y in 0..H as usize {
        for x in 0..W as usize {
            let d = ((x as f64 + 0.5) / H as f64 - c[0] * 16.0 / 9.0).hypot((y as f64 + 0.5) / H as f64 - c[1]);
            if d < R - 0.015 {
                sharp = sharp.max(far(part.at(x, y), bare.at(x, y)));
                n += 1
            } else if d > R + 0.015 {
                soft = soft.max(far(part.at(x, y), full.at(x, y)))
            }
        }
    }
    assert!(n > 10_000 && sharp < 1.0 / 1023.0 && soft < 3e-3 && max_diff(&full, &bare) > 0.1, "{sharp} {soft}");
    let _ = std::fs::remove_file(mask::file(MEDIA, 0, &o));
}
/// A qualifier picks what an effect works on: where its key is nothing the picture is as it was, where it is all the effect is whole, between in its share.
#[test]
fn a_qualifier_limits_an_effect() {
    let none = |_: &mut Node, _: &mut Grade| {};
    for (kind, v) in [("gaussian_blur", json!({"radius": 40})), ("posterize", json!({"levels": 3})), ("tint", json!({}))] {
        let keyed = |n: &mut Node, g: &mut Grade| {
            let mut k = Node { id: KEY, inputs: vec![0], ..Default::default() };
            for (id, x) in [("qual_on", json!(true)), ("qual_mode", json!("luma")), ("qual_lum", json!([0.45, 1.0, 0.1, 0.0]))] {
                k.params.set_json(schemas::node(), id, &x, None).unwrap()
            }
            g.nodes.push(k);
            n.key_in = KEY;
        };
        let (bare, full) = (shot(Scene::Vista, None, none, 0), shot(Scene::Vista, Some((kind, v.clone())), none, 0));
        let part = shot(Scene::Vista, Some((kind, v.clone())), keyed, 0);
        let (mut off, mut on, mut no, mut nf) = (0f32, 0f32, 0, 0);
        for i in 0..bare.px.len() {
            let l = luma(bare.px[i]);
            if l < 0.33 {
                off = off.max(far(part.px[i], bare.px[i]));
                no += 1
            } else if l > 0.47 && l < 0.99 {
                on = on.max(far(part.px[i], full.px[i]));
                nf += 1
            }
        }
        assert!(no > 2000 && nf > 2000 && off < 1.0 / 1023.0 && on < 4e-3, "{kind}: {off} where the key is nothing ({no}), {on} where it is all ({nf})");
        assert!(max_diff(&part, &bare) > 0.05, "{kind}");
    }
}
/// Settings with which an effect does something, where those it comes with do nothing.
fn active(id: &str) -> Value {
    match id {
        "lens_distortion" => json!({"amount": 30}),
        "corner_pin" => json!({"top_left": [0.1, 0.12], "top_right": [0.85, 0.02], "bottom_left": [0.04, 0.9], "bottom_right": [0.95, 0.8]}),
        "color_space_transform" => json!({"in_space": "rec709", "out_space": "slog3-sgamut3cine"}),
        "lut" => json!({"path": "builtin:teal_orange"}),
        "ocio" => json!({"mode": "cdl", "slope": [1.2, 1.0, 0.8], "saturation": 0.7}),
        "matte_tools" => json!({"low": 0.1, "high": 0.4, "gamma": 2.0, "invert": true}),
        "chromatic_correction" => json!({"red": 12, "blue": -12}),
        "flicker_removal" => json!({"mode": "time_lapse", "frames": 4}),
        "pin_warp" => json!({"to1": [0.3, 0.22], "to4": [0.7, 0.8]}),
        "curve_warp" => json!({"top_a": [0.33, 0.1], "top_b": [0.66, 0.1]}),
        "focus" => json!({"by": "distance", "distance": 0.1}),
        // (what footage for a display holds of light is near white)
        "optics_diffraction" | "optics_reflections" => json!({"threshold": 0.3, "amount": 400}),
        _ => found_active(id).unwrap_or(json!({})),
    }
}
const MOMENTS: [&str; 7] = ["echo", "stop_motion", "smear", "time_displace", "dust", "repair_frame", "remove"];
/// Effects of several moments of a clip do nothing as a node, and say so.
#[test]
fn other_moments_are_for_the_clip() {
    for kind in MOMENTS {
        let mut s = Setup::new(W, H);
        let bare = scene_frame(Scene::Portrait, W as usize, H as usize);
        let shot = |s: Setup| {
            let (p, q) = s.build();
            let f = bare.clone();
            render_info(&Plan::build(&p, &q, Time::SECOND, &opts(W, H)), &move |_: &Need| Some(f.clone()))
        };
        let (plain, _) = shot(Setup::new(W, H));
        let n = Node { id: FX, kind: NodeType::Fx, inputs: vec![0], fx: kind.into(), ..Default::default() };
        s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: FX, ..Default::default() }));
        let (p, i) = shot(s);
        assert!(max_diff(&p, &plain) < 2e-3 && i.warnings.iter().any(|w| w.contains("other moments")), "{kind}: {} {:?}", max_diff(&p, &plain), i.warnings);
    }
}
/// Every effect there is, by the mask of a thing that moves and by the key of a brightness: where it is not, the picture is what it was.
#[test]
fn every_effect_is_limited_by_a_mask_and_by_a_key() {
    let (w, h) = (320u32, 180u32);
    let o = disc("every");
    deep_of(MEDIA);
    let clean = scene(Scene::Portrait, w as usize, h as usize);
    // it flickers a little, so that what evens that out has something to do
    let frames: Vec<pn_media::FrameRef> = (0..34)
        .map(|i| {
            let k = 1.0 + 0.10 * (i as f32 * 2.1).sin();
            let p = Pic { px: clean.px.iter().map(|c| [c[0] * k, c[1] * k, c[2] * k, 1.0]).collect(), ..(*clean).clone() };
            frame_rgba_at(&p, i, Time::from_secs(i as f64 / 24.0))
        })
        .collect();
    let shot = |fx: Option<&str>, limit: &dyn Fn(&mut Node, &mut Grade)| {
        let mut s = Setup::new(w, h);
        let m = s.clip.media;
        Arc::make_mut(s.p.media.get_mut(&m).unwrap()).info.fingerprint = MEDIA;
        s.p.color.defaults.mode = PipelineMode::Bypass;
        // (what fills the frame behind a picture wants one that does not)
        if let Some(kind) = fx {
            let e = effect(kind, active(kind));
            let mut g = Grade::default();
            let mut n = Node { id: FX, kind: NodeType::Fx, inputs: vec![0], fx: kind.into(), params: e.params, ..Default::default() };
            limit(&mut n, &mut g);
            g.nodes.push(n);
            g.output = FX;
            s.clip.grade = Some(Arc::new(g));
        }
        let (p, q) = s.build();
        let rate = q.rate;
        let f = frames.clone();
        render_at(&p, &q, rate.from_frame(14), &opts(w, h), &move |n: &Need| Some(f[(rate.to_frame_round(n.about()).max(0) as usize).min(33)].clone()))
    };
    let keyed = |n: &mut Node, g: &mut Grade| {
        let mut k = Node { id: KEY, inputs: vec![0], ..Default::default() };
        for (id, x) in [("qual_on", json!(true)), ("qual_mode", json!("luma")), ("qual_lum", json!([0.45, 1.0, 0.05, 0.0]))] {
            k.params.set_json(schemas::node(), id, &x, None).unwrap()
        }
        g.nodes.push(k);
        n.key_in = KEY;
    };
    let none = |_: &mut Node, _: &mut Grade| {};
    let bare = shot(None, &none);
    let c = center(14);
    let (mut seen, mut still) = (0, vec![]);
    // (a node has no other moments: `other_moments_are_for_the_clip`)
    // (style transfer asks for a model that a person brings: commands/b_raw7_style)
    for s in schemas::VIDEO_FX.iter().filter(|s| !MOMENTS.contains(&s.id) && s.id != "style_transfer") {
        let full = shot(Some(s.id), &none);
        if max_diff(&full, &bare) < 0.01 {
            still.push(s.id)
        } else {
            seen += 1
        }
        let (by_mask, by_key) = (shot(Some(s.id), &|n, _| window(n, &o, false)), shot(Some(s.id), &keyed));
        let (mut out, mut on, mut dark, mut lit) = (0f32, 0f32, 0f32, 0f32);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let d = ((x as f64 + 0.5) / h as f64 - c[0] * 16.0 / 9.0).hypot((y as f64 + 0.5) / h as f64 - c[1]);
                if d > R + 0.02 {
                    out = out.max(far(by_mask.at(x, y), bare.at(x, y)))
                } else if d < R - 0.02 {
                    on = on.max(far(by_mask.at(x, y), full.at(x, y)))
                }
                let l = luma(bare.at(x, y));
                if l < 0.38 {
                    dark = dark.max(far(by_key.at(x, y), bare.at(x, y)))
                } else if l > 0.47 && l < 0.99 {
                    lit = lit.max(far(by_key.at(x, y), full.at(x, y)))
                }
            }
        }
        assert!(out < 1.0 / 1023.0 && on < 4e-3, "{} by a mask: {out} outside, {on} inside", s.id);
        assert!(dark < 1.0 / 1023.0 && lit < 4e-3, "{} by a key: {dark} where the key is nothing, {lit} where it is all", s.id);
    }
    println!("{seen} effects do something; these not: {still:?}");
    // nothing moves that could be blurred along its way, no pixel is named, a mask without outlines takes nothing away, and no network for the age of
    // faces is here (b_vector_blur.rs, b_clip_masks.rs, vision face_age)
    still.retain(|x| !["vector_blur", "motion_deblur", "mask", "patch", "dead_pixels", "retouch", "face_age"].contains(x));
    assert!(still.len() <= 3, "{still:?}");
    let _ = std::fs::remove_file(mask::file(MEDIA, 0, &o));
}
/// An effect that decides how much of the picture there is does so in its window and its key alone: in it the key is the key, outside of it all is there.
#[test]
fn a_key_of_a_node_works_in_its_window() {
    let (w, h) = (320u32, 180u32);
    let clean = scene(Scene::Green, w as usize, h as usize);
    let o = disc("keyed");
    let shot = |kind: &str, v: Value, limited: bool| {
        let mut s = Setup::new(w, h);
        let m = s.clip.media;
        Arc::make_mut(s.p.media.get_mut(&m).unwrap()).info.fingerprint = MEDIA;
        s.p.color.defaults.mode = PipelineMode::Bypass;
        let e = effect(kind, v);
        let mut n = Node { id: FX, kind: NodeType::Fx, inputs: vec![0], fx: kind.into(), params: e.params, ..Default::default() };
        if limited {
            window(&mut n, &o, false)
        }
        s.clip.grade = Some(Arc::new(Grade { nodes: vec![n], output: FX, ..Default::default() }));
        let (p, q) = s.build();
        let rate = q.rate;
        let pic = clean.clone();
        render_at(&p, &q, rate.from_frame(14), &RenderOpts { transparent: true, ..opts(w, h) }, &move |n: &Need| Some(frame_idx(&pic, rate.to_frame(n.about()))))
    };
    let c = center(14);
    for (kind, v) in [("chroma_key", json!({})), ("luma_key", json!({"low": 0.5})), ("lens_distortion", json!({"amount": 60}))] {
        let (full, part) = (shot(kind, v.clone(), false), shot(kind, v, true));
        let (mut inside, mut gone, mut kept) = (0f32, 0, 0);
        for y in 0..h as usize {
            for x in 0..w as usize {
                let d = ((x as f64 + 0.5) / h as f64 - c[0] * 16.0 / 9.0).hypot((y as f64 + 0.5) / h as f64 - c[1]);
                let (a, b) = (full.at(x, y), part.at(x, y));
                if d < R - 0.02 {
                    inside = inside.max((0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max));
                    gone += (b[3] < 0.1) as u32
                } else if d > R + 0.02 {
                    assert!(b[3] > 0.999 && far(b, clean.at(x, y)) < 4e-3, "{kind} at {x},{y}: {b:?} of {:?}", clean.at(x, y));
                    kept += (a[3] < 0.5) as u32
                }
            }
        }
        println!("{kind}: {inside} inside, {gone} keyed there, {kept} outside that the effect alone takes");
        assert!(inside < 6e-3, "{kind}: {inside}");
        assert!(kept > 300 && (kind == "lens_distortion" || gone > 100), "{kind}: {gone} {kept}");
    }
    let _ = std::fs::remove_file(mask::file(MEDIA, 0, &o));
}
/// Outlines of effects of a clip lie on its picture, whatever the clip does with that picture on the screen, for effects of every kind: of a point, around
/// one, of the frame, painted. Also where the picture is of another shape than the frame.
#[test]
fn outlines_lie_on_the_picture_of_the_clip() {
    use pn_model::vector::{VShape, ellipse};
    let (w, h) = (640u32, 360u32);
    let wide = json!({"zoom": [0.6, 0.6], "rotation": 30});
    for (place, pw) in [(json!({}), w), (json!({"zoom": [0.5, 0.5], "position": [60, 20]}), w), (json!({"zoom": [2.0, 2.0], "position": [40, -30]}), w), (wide, w), (json!({}), 480), (json!({"zoom": [0.7, 0.7], "rotation": -20}), 480)] {
        let f = frame_rgba(&Pic::flat(pw as usize, h as usize, [0.5, 0.3, 0.2, 1.0]));
        // the first effect decides on what kind of picture the second one works, which is limited
        for kind in ["", "gaussian_blur", "monochrome", "vignette", "mosaic", "tint", "dehaze"] {
            let shot = |on: bool| {
                let mut s = Setup::new(w, h);
                for (k, x) in place.as_object().unwrap() {
                    s.clip.video.set_json(schemas::clip_video(), k, x, None).unwrap()
                }
                let m = s.clip.media;
                let v = &mut Arc::make_mut(s.p.media.get_mut(&m).unwrap()).info.video[0];
                (v.width, v.coded_w) = (pw, pw);
                if !kind.is_empty() {
                    s.clip.fx.push(Effect { id: 6, ..effect(kind, json!({})) })
                }
                if on {
                    let m = vec![Arc::new(VShape::new(1, ellipse([0.4, 0.55], [0.08, 0.1])))];
                    s.clip.fx.push(Effect { masks: m, id: 5, ..effect("invert", json!({})) })
                }
                let (p, q) = s.build();
                let g = f.clone();
                render_at(&p, &q, Time::ZERO, &opts(w, h), &move |_: &Need| Some(g.clone()))
            };
            let (a, b) = (shot(false), shot(true));
            let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
            for j in 0..h as usize {
                for i in 0..w as usize {
                    // (a pixel of the rim counts for its share)
                    let d = (far(a.at(i, j), b.at(i, j)) as f64 / 0.2).min(1.0);
                    (x, y, n) = (x + d * (i as f64 + 0.5), y + d * (j as f64 + 0.5), n + d)
                }
            }
            // where the place of the picture is on the screen
            let v = |k: &str, d: [f64; 2]| place[k].as_array().map_or(d, |a| [a[0].as_f64().unwrap(), a[1].as_f64().unwrap()]);
            let (z, p, r) = (v("zoom", [1.0, 1.0]), v("position", [0.0, 0.0]), place["rotation"].as_f64().unwrap_or(0.0).to_radians());
            let (u, t) = ((0.4 - 0.5) * pw as f64 * z[0], (0.55 - 0.5) * 360.0 * z[1]);
            let want = [320.0 + p[0] + u * r.cos() - t * r.sin(), 180.0 + p[1] + u * r.sin() + t * r.cos()];
            let area = std::f64::consts::PI * 0.08 * pw as f64 * 0.1 * 360.0 * z[0] * z[1];
            assert!((x / n - want[0]).hypot(y / n - want[1]) < 1.0 && (n / area - 1.0).abs() < 0.06, "{kind} {place} {pw}: {:.1},{:.1} ({n:.0}) not {want:?} ({area:.0})", x / n, y / n);
        }
    }
}
