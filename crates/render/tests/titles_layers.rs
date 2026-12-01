//! Soft layers of titles (shadow, glow, inner shadow, bevel) against pictures of another build: POUNCE_DUMP=<dir> writes, POUNCE_AGAINST=<dir> compares.
//! Without them: the layers of one title do not depend on each other.
use pn_base::*;
use pn_color::*;
use pn_gpu::*;
use pn_model::schemas::{self, TITLE_ANIMS, TITLE_HOLDS, TITLE_PRESETS};
use pn_model::*;
use pn_render::titles::{self, Encoding, Request};
use pn_render::*;

fn make(json: &str) -> ParamSet {
    let mut p = ParamSet::default();
    let v: serde_json::Value = serde_json::from_str(json).unwrap();
    for (k, v) in v.as_object().unwrap() {
        p.set_json(schemas::title(), k, v, None).unwrap();
    }
    p
}
fn frame(p: &ParamSet, tau: f64, w: u32, h: u32) -> Vec<f32> {
    let enc = Encoding::new(space("rec709"), 203.0, 100.0);
    let r = Request { params: p, t: Time::from_secs(tau), tau, dur: 4.0, w, h, enc };
    let t = titles::render_framed(&gpu().main, &r, &[], Time::from_secs(tau), 0.04).unwrap();
    read_image(&gpu().main, &t, "rec709").unwrap().px.into_iter().flatten().collect()
}
const ALL: &str = r##""shadow":1,"shadow_blur":14,"shadow_strength":300,"glow":1,"glow_radius":26,"glow_color":"#27b8ff","inner":1,"inner_blur":5,"bevel":1,"bevel_size":4,"stroke_width":3,"stroke2_width":3,"stroke2_color":"#d4145a","stroke3_width":2,"fill":1"##;
fn cases() -> Vec<(String, ParamSet, f64)> {
    let mut v = vec![];
    for (i, a) in TITLE_ANIMS.iter().enumerate().skip(1) {
        let p = make(&format!(r##"{{"text":"光是 Light","size":110,"weight":800,{ALL},"anim_in":{i},"anim_in_dur":1,"anim_out":{i},"anim_out_dur":1}}"##));
        for t in [0.1, 0.35, 0.6, 0.9, 2.0, 3.2, 3.6, 3.9] {
            v.push((format!("{}-{t}", a.id), p.clone(), t))
        }
    }
    for (i, a) in TITLE_HOLDS.iter().enumerate().skip(1) {
        let p = make(&format!(r##"{{"text":"光是 Light","size":110,"weight":800,{ALL},"anim_hold":{i}}}"##));
        for t in [0.5, 1.3, 2.1] {
            v.push((format!("hold-{}-{t}", a.id), p.clone(), t))
        }
    }
    for x in TITLE_PRESETS {
        v.push((format!("preset-{}", x.id), titles::preset(x.id).unwrap(), 2.0))
    }
    for (k, blur) in [0.0, 0.5, 1.0, 2.0, 5.0, 20.0, 60.0, 200.0].into_iter().enumerate() {
        v.push((format!("layer-shadow-{k}"), make(&format!(r##"{{"text":"阴影 Ag","size":150,"shadow":1,"shadow_blur":{blur}}}"##)), 2.0));
        let g = f32::max(blur, 1.0);
        v.push((format!("layer-glow-{k}"), make(&format!(r##"{{"text":"发光 Ag","size":150,"glow":1,"glow_radius":{g}}}"##)), 2.0));
        v.push((format!("layer-inner-{k}"), make(&format!(r##"{{"text":"内 Ag","size":150,"inner":1,"inner_blur":{}}}"##, f32::min(blur, 100.0))), 2.0));
        v.push((format!("layer-bevel-{k}"), make(&format!(r##"{{"text":"浮 Ag","size":150,"bevel":1,"bevel_size":{}}}"##, g.min(50.0))), 2.0));
    }
    v
}
#[test]
fn the_same_as_another_build() {
    let (dump, against) = (std::env::var_os("POUNCE_DUMP"), std::env::var_os("POUNCE_AGAINST"));
    if dump.is_none() && against.is_none() {
        return;
    }
    let (w, h) = (640u32, 270u32);
    let mut worst = (0.0f32, String::new());
    let mut over = 0;
    let list = cases();
    for (name, p, t) in &list {
        let x = frame(p, *t, w, h);
        if let Some(d) = &dump {
            std::fs::create_dir_all(d).unwrap();
            std::fs::write(std::path::Path::new(d).join(name), bytemuck::cast_slice::<f32, u8>(&x)).unwrap();
        }
        if let Some(d) = &against {
            let b = std::fs::read(std::path::Path::new(d).join(name)).unwrap();
            let y: &[f32] = bytemuck::cast_slice(&b);
            let top = x.iter().zip(y).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            if top > 1.0 / 255.0 {
                over += 1;
                println!("{name}: {:.2} of 255", top * 255.0)
            }
            if top > worst.0 {
                worst = (top, name.clone())
            }
        }
    }
    println!("{} pictures, the most {:.3} of 255 ({})", list.len(), worst.0 * 255.0, worst.1);
    assert_eq!(over, 0);
}
/// A layer is what it is alone, whatever others were made from the same reductions.
#[test]
fn layers_do_not_depend_on_each_other() {
    let (w, h) = (640u32, 270u32);
    let of = |more: &str| frame(&make(&format!(r##"{{"text":"光 Ag","size":180,"color":"#00000000"{more}}}"##)), 2.0, w, h);
    let shadow = |b: f32| format!(r##","shadow":1,"shadow_blur":{b},"shadow_color":"#ffffffff""##);
    // a glow that cannot be seen makes reductions, and the shadow is made from them
    let unseen = |r: f32| format!(r##","glow":1,"glow_color":"#00000000","glow_radius":{r}"##);
    for b in [8.0, 20.0, 60.0, 150.0] {
        for r in [4.0, 30.0, 120.0, 300.0] {
            let (x, y) = (of(&shadow(b)), of(&(shadow(b) + &unseen(r))));
            let top = x.iter().zip(&y).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
            assert!(top < 0.5 / 255.0, "shadow {b}, glow {r}: {:.3} of 255", top * 255.0);
        }
    }
}
