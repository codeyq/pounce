//! Defaults of the light effects on scene light: one click on halation, glow, light rays, film look or lens blur may not repaint a sunset, snow or a
//! neon street. A threshold that has been set keeps its old meaning; display pictures are not touched by any of this.
mod common;
use common::*;
use pn_base::*;
use pn_model::Effect;
use pn_render::*;
use serde_json::{Value, json};

const W: usize = 640;
const H: usize = 360;
fn hash(i: i32, j: i32, k: i32) -> f32 {
    let mut h = (i as u32).wrapping_mul(0x8da6b343) ^ (j as u32).wrapping_mul(0xd8163841) ^ (k as u32).wrapping_mul(0xcb1ab31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1e995);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}
fn rnd(i: i32, j: i32, k: i32) -> f32 {
    hash(i, j, 300 + k)
}
/// Scene light (1 = diffuse white) of a low sun over the sea, sunlit snow and a street with lamps.
fn sunset(x: f32, y: f32, i: i32, j: i32) -> [f32; 3] {
    let sky = 0.08 + 0.35 * (1.0 - y).powi(2);
    let d = (x - 0.85).hypot(y - 0.30);
    if d < 0.02 {
        return [30.0, 24.0, 16.0];
    }
    if y < 0.55 {
        return [sky * 1.3, sky, sky * 0.7];
    }
    let g = 0.04 + 0.05 * rnd(i / 6, j / 2, 1);
    // glints: a road of small bright spots under the sun
    if (x - 0.85).abs() < 0.05 + (y - 0.55) * 0.35 && rnd(i / 2, j, 2) > 0.94 {
        let k = 3.0 + 9.0 * rnd(i / 2, j, 3);
        return [k, k * 0.9, k * 0.6];
    }
    [g * 1.2, g, g * 0.8]
}
fn snow(x: f32, y: f32, i: i32, j: i32) -> [f32; 3] {
    if y < 0.25 + 0.15 * (x * 9.0).sin().abs() {
        return [0.25, 0.34, 0.5];
    }
    // ridges in the sun up to three times diffuse white, the rest in shade
    let lit = (x * 23.0 + y * 31.0).sin() + (x * 7.0).cos() * 0.6 > 0.2;
    let t = 0.9 + 0.25 * rnd(i, j, 4);
    if lit { [2.5 * t, 2.4 * t, 2.2 * t] } else { [0.35 * t, 0.42 * t, 0.55 * t] }
}
fn city(x: f32, y: f32, _i: i32, _j: i32) -> [f32; 3] {
    let mut c = [0.02, 0.022, 0.03];
    for k in 0..60 {
        let (lx, ly, r) = (1.75 * hash(k, 5, 301), 0.1 + 0.6 * hash(k, 6, 301), 0.006 + 0.012 * hash(k, 7, 301));
        if (x - lx).hypot(y - ly) < r {
            let i = 0.8 + 3.0 * hash(k, 8, 301);
            let col = [[1.0, 0.9, 0.7], [1.0, 0.3, 0.25], [0.3, 1.0, 0.9], [0.8, 0.5, 1.0]][(k % 4) as usize];
            c = std::array::from_fn(|n| col[n] * i)
        }
    }
    c
}
type Scene3 = fn(f32, f32, i32, i32) -> [f32; 3];
const SCENES: [(&str, Scene3); 3] = [("sunset", sunset), ("snow", snow), ("city", city)];
fn footage(space: &str, f: Scene3) -> pn_media::FrameRef {
    let cs = pn_color::find_space(space).unwrap().space;
    frame_rgba(&Pic::from_fn(W, H, |x, y, i, j| {
        let l = f(x, y, i, j);
        let v = l.map(|v| cs.tf.encode(v as f64) as f32);
        [v[0], v[1], v[2], 1.0]
    }))
}
fn shown(space: &str, f: &pn_media::FrameRef, fx: Option<Effect>) -> Pic {
    let mut s = Setup::space(W as u32, H as u32, space);
    s.clip.fx = fx.into_iter().collect();
    let (p, q) = s.build();
    let f = f.clone();
    render_at(&p, &q, Time::ZERO, &opts(W as u32, H as u32), &move |_: &Need| Some(f.clone()))
}
/// How much one click on `id` changes: mean of the display picture, and the 99th percentile of the change.
fn changed(space: &str, scene: Scene3, id: &str, v: Value) -> (f32, f32) {
    let f = footage(space, scene);
    let (a, b) = (shown(space, &f, None), shown(space, &f, Some(effect(id, v))));
    let mut d: Vec<f32> = a.px.iter().zip(&b.px).map(|(p, q)| (q[0] + q[1] + q[2] - p[0] - p[1] - p[2]).abs() / 3.0).collect();
    d.sort_by(f32::total_cmp);
    let m = |p: &Pic| p.px.iter().map(|c| c[0].min(1.0) + c[1].min(1.0) + c[2].min(1.0)).sum::<f32>() / (3 * p.px.len()) as f32;
    (m(&b) - m(&a), d[d.len() * 99 / 100])
}
#[test]
fn one_click_does_not_repaint_a_scene() {
    let mut bad = vec![];
    for space in ["slog3-sgamut3cine", "nlog", "dlogm", "hlg"] {
        if pn_color::find_space(space).is_none() {
            continue;
        }
        for (name, scene) in SCENES {
            for (id, most) in [("halation", 0.012), ("glow", 0.012), ("light_rays", 0.05), ("film_look", 0.035), ("lens_blur", 0.05)] {
                let v = if id == "film_look" {
                    json!({"strength": 0, "grain": 0})
                } else if id == "lens_blur" {
                    json!({"radius": 8})
                } else {
                    json!({})
                };
                let (m, p99) = changed(space, scene, id, v);
                println!("ONE {space:18} {name:7} {id:10} mean {m:+.4} p99 {p99:.3}");
                if m.abs() > most {
                    bad.push(format!("{space} {name} {id}: {m:+.4}"))
                }
            }
        }
    }
    assert!(bad.is_empty(), "{bad:#?}");
}
/// The default takes display pictures as it always did, and a threshold of one's own is worth what it was worth.
#[test]
fn display_pictures_and_own_thresholds_are_as_they_were() {
    let f = scene_frame(Scene::Night, 480, 270);
    for (id, old) in [("halation", 0.65), ("glow", 0.7), ("light_rays", 0.6), ("lens_blur", 0.8)] {
        let mut s = Setup::new(480, 270);
        let draw = |s: &mut Setup, v: Value| {
            s.clip.fx = vec![effect(id, v)];
            let (p, q) = (Setup { p: s.p.clone(), clip: s.clip.clone(), w: 480, h: 270, rate: s.rate }).build();
            let f = f.clone();
            render_at(&p, &q, Time::ZERO, &opts(480, 270), &move |_: &Need| Some(f.clone()))
        };
        let (untouched, set) = (draw(&mut s, json!({})), draw(&mut s, json!({"threshold": old})));
        assert!(max_diff(&untouched, &set) < 2e-4, "{id}: {}", max_diff(&untouched, &set));
    }
    // a threshold of one's own in numbers of a display (files of minor version 1) lets in much more of a sunset than the automatic one
    let (auto, _) = changed("slog3-sgamut3cine", sunset, "halation", json!({}));
    let (own, _) = changed("slog3-sgamut3cine", sunset, "halation", json!({"threshold": 0.64, "scene_light": false}));
    assert!(own > 4.0 * auto.max(1e-3), "{own} against {auto}");
}

fn automatic_of(space: &str, f: &pn_media::FrameRef, fx: &Effect, id: &str) -> pn_render::automatic::Automatic {
    let mut s = Setup::space(W as u32, H as u32, space);
    s.clip.fx = vec![fx.clone()];
    let clip = s.clip.id;
    let (p, q) = s.build();
    let d = pn_model::schemas::video_fx(&fx.kind).unwrap().def(id).unwrap();
    let _ = f;
    pn_render::automatic::automatic(&p, &q, clip, pn_render::automatic::At::Effect(fx.id), d, Time::ZERO).unwrap()
}
/// What the panel shows for a threshold that nobody set is the number in use: typing it changes nothing, on every kind of footage.
#[test]
fn typing_the_shown_number_changes_nothing() {
    for space in ["slog3-sgamut3cine", "nlog", "dlogm", "hlg", "rec709"] {
        if pn_color::find_space(space).is_none() {
            continue;
        }
        for (id, param) in [
            ("halation", "threshold"),
            ("glow", "threshold"),
            ("light_rays", "threshold"),
            ("lens_blur", "threshold"),
            ("film_look", "halation_threshold"),
        ] {
            let f = footage(space, sunset);
            let kind = effect(id, json!({}));
            let a = automatic_of(space, &f, &kind, param);
            let (none, typed) = (shown(space, &f, Some(kind)), shown(space, &f, Some(effect(id, json!({param: a.value})))));
            let d = max_diff(&none, &typed);
            assert!(d < 2e-3, "{space} {id}: typing {} changes the picture by {d}", a.value);
            // a display picture holds nothing above white: the number is the old one
            let def = pn_model::schemas::video_fx(id).unwrap().def(param).unwrap().def[0];
            if space == "rec709" {
                assert!((a.value - def).abs() < 1e-6 && a.headroom == 1.0, "{id}: {a:?}");
            } else {
                assert!(a.headroom > 1.0 && a.value > def, "{space} {id}: {a:?}");
            }
            // what is set at the number of the default is set
            let set = effect(id, json!({param: def}));
            assert!(!set.params.is_default(param), "{id}");
        }
    }
    let a = automatic_of("slog3-sgamut3cine", &footage("slog3-sgamut3cine", sunset), &effect("halation", json!({})), "threshold");
    assert!((a.value - 3.99).abs() < 0.05, "{a:?}");
}
/// The switch of older files: the number is the display's, and so is the picture.
#[test]
fn files_of_before_keep_their_look() {
    use pn_model::serialize::project_from_str;
    let mut s = Setup::space(W as u32, H as u32, "slog3-sgamut3cine");
    let def = |id: &str, v: Value| effect(id, v);
    s.clip.fx = vec![
        def("halation", json!({})),
        def("glow", json!({"threshold": 1.5})),
        def("film_look", json!({})),
        def("lens_blur", json!({"radius": 4})),
    ];
    let clip = s.clip.id;
    let (p, _) = s.build();
    let mut file: Value = serde_json::to_value(&*p).unwrap();
    file["minor"] = json!(1);
    let old = project_from_str(&file.to_string(), None).unwrap();
    let q = old.sequences.values().next().unwrap().clone();
    let fx = &q.clip(clip).unwrap().fx;
    assert!(fx.iter().all(|f| f.params.float(pn_model::schemas::video_fx(&f.kind).unwrap(), "scene_light", Time::ZERO) < 0.5), "{fx:?}");
    assert!(fx[0].params.is_default("threshold") && !fx[1].params.is_default("threshold"));
    // the number shown is the one of then
    let d = pn_model::schemas::video_fx("halation").unwrap().def("threshold").unwrap();
    let p = std::sync::Arc::new(old);
    let a = pn_render::automatic::automatic(&p, &q, clip, pn_render::automatic::At::Effect(fx[0].id), d, Time::ZERO).unwrap();
    assert_eq!((a.value, a.headroom), (0.65, 1.0));
    // and what is written now is not changed again
    let again = project_from_str(&serde_json::to_string(&*p).unwrap(), None).unwrap();
    assert_eq!(again.minor, pn_model::FORMAT_MINOR);
    let new = Setup::space(W as u32, H as u32, "slog3-sgamut3cine").build().0;
    let back = project_from_str(&serde_json::to_string(&*new).unwrap(), None).unwrap();
    assert_eq!(back.minor, pn_model::FORMAT_MINOR);
}
