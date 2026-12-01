//! Nodes of compositions against formulas that no test asked (comp-masks, comp-color, comp-merge, comp-transform; by QA): a range of light, colour or saturation as a mask, and every operation between the channels of two
//! pictures, the blend modes of a merge, bars and crops, each pixel against its formula.
mod common;
use common::*;
use pn_base::*;
use pn_media::FrameRef;
use pn_model::edit::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 320;
const H: u32 = 180;
fn light(c: f32) -> f32 {
    c.signum() * c.abs().powf(2.4)
}
/// Codes of a display of 2.4: every mixture of two ramps and their difference.
fn shot() -> (FrameRef, Vec<[f32; 3]>) {
    let mut v = vec![];
    for j in 0..H {
        for i in 0..W {
            let (x, y) = ((i as f32 + 0.5) / W as f32, (j as f32 + 0.5) / H as f32);
            v.push([x, y, ((x - y).abs() * 0.8 + 0.1).min(1.0)])
        }
    }
    let l = v.clone();
    (frame(&Pic::from_fn(W as usize, H as usize, move |_, _, i, j| { let c = l[j as usize * W as usize + i as usize]; [c[0], c[1], c[2], 1.0] })), v)
}
fn add(p: &mut Project, g: Id, kind: &str, v: Value) -> Id {
    let k = comp_kinds::kind(kind).unwrap();
    let mut params = ParamSet::default();
    for (id, x) in v.as_object().unwrap() {
        params.set_json(k.schema, id, x, None).unwrap()
    }
    add_comp_node(p, g, &NewNode { kind: kind.into(), params, ..Default::default() }).unwrap()
}
fn wire(p: &mut Project, g: Id, from: Id, to: Id, port: &str) {
    let i = p.comp(g).unwrap().find(to).unwrap().info().unwrap().port_named(port).unwrap();
    connect_comp_nodes(p, g, from, to, i).unwrap()
}
fn drawn(f: &FrameRef, graph: impl FnOnce(&mut Project, Id, Id) -> Id) -> Pic {
    let (p, s) = Setup::space(W, H, "rec709").build();
    let mut p = Project::clone(&p);
    let (_, g) = comp_of_clips(&mut p, s.id, &[s.video[0].clips[0].id], "").unwrap();
    let l = p.comp(g).unwrap().nodes[0].id;
    let o = graph(&mut p, g, l);
    connect_comp_nodes(&mut p, g, o, 0, 0).unwrap();
    let p = Arc::new(p);
    let f = f.clone();
    render_at(&p, p.seq(s.id).unwrap(), Time::SECOND, &RenderOpts { transparent: true, ..opts(W, H) }, &move |_: &Need| Some(f.clone()))
}
/// A range picks what lies between its ends on the scale of a display, and softly beside them, of every channel, also the other way round.
#[test]
fn a_range_picks_what_lies_between_its_ends() {
    let (f, codes) = shot();
    let of = |c: [f32; 3], channel: &str| -> f32 {
        let l = c.map(light);
        match channel {
            "luma" => (0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]).powf(1.0 / 2.4),
            "red" => c[0],
            "green" => c[1],
            "blue" => c[2],
            _ => {
                let (a, b) = (l.iter().copied().fold(0.0f32, f32::max), l.iter().copied().fold(9.0f32, f32::min));
                if a > 1e-6 { (a - b) / a } else { 0.0 }
            }
        }
    };
    let s = |x: f32| { let x = x.clamp(0.0, 1.0); x * x * (3.0 - 2.0 * x) };
    for channel in ["luma", "red", "green", "blue", "saturation"] {
        for (low, high, ls, hs, invert) in [(0.3f32, 0.6f32, 0.1f32, 0.2f32, false), (0.3, 0.6, 0.1, 0.2, true), (0.0, 0.5, 0.0, 0.1, false), (0.5, 1.0, 0.25, 0.0, false), (0.4, 0.5, 0.0, 0.0, false)] {
            let got = drawn(&f, |p, g, l| {
                let white = add(p, g, "color", json!({"color": "#ffffff"}));
                let m = add(p, g, "mask.range", json!({"channel": channel, "low": low, "high": high, "low_soft": ls, "high_soft": hs, "invert": invert}));
                connect_comp_nodes(p, g, l, m, 0).unwrap();
                let a = add(p, g, "alpha.set", json!({}));
                wire(p, g, white, a, "image");
                wire(p, g, m, a, "matte");
                a
            });
            let (mut off, mut worst, mut inside, mut soft) = (0.0f64, 0.0f32, 0, 0);
            for (i, c) in codes.iter().enumerate() {
                // (how much colour there is next to black is not well said)
                if channel == "saturation" && c.iter().all(|v| *v < 0.3) {
                    continue;
                }
                let v = of(*c, channel);
                let lo = if low <= 0.0 { 1.0 } else if ls > 0.0 { s((v - low + ls) / ls) } else { (v >= low) as u8 as f32 };
                let hi = if high >= 1.0 { 1.0 } else if hs > 0.0 { 1.0 - s((v - high) / hs) } else { (v <= high) as u8 as f32 };
                let want = if invert { 1.0 - lo * hi } else { lo * hi };
                let d = (got.px[i][3] - want).abs();
                // (beside a hard end a pixel may be on either side)
                let edge = (ls <= 0.0 && low > 0.0 && (v - low).abs() < 2e-3) || (hs <= 0.0 && high < 1.0 && (v - high).abs() < 2e-3);
                off += d as f64;
                worst = worst.max(if edge { 0.0 } else { d });
                inside += (want > 0.99) as usize;
                soft += (want > 0.05 && want < 0.95) as usize;
            }
            assert!(worst < if channel == "saturation" { 0.06 } else { 0.03 } && off / (codes.len() as f64) < 2e-3, "{channel} {low} to {high}, soft {ls} {hs}, inverted {invert}: worst {worst}, mean {}", off / codes.len() as f64);
            assert!(channel == "saturation" || inside + soft > 150 && (soft > 200 || ls + hs == 0.0), "{channel} {low} {high}: {inside} {soft}");
        }
    }
}
/// Channel booleans: every operation between every kind of channel, of two pictures, in light.
#[test]
fn every_operation_between_channels_is_its_formula() {
    let (f, codes) = shot();
    let b = [0.6f32, 0.35, 0.8];
    let hex = b.map(|v| if v < 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 });
    let luma = |c: [f32; 3]| 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    type F = fn(f32, f32) -> f32;
    let ops: [(&str, F); 8] = [
        ("replace", |_, y| y),
        ("add", |x, y| x + y),
        ("subtract", |x, y| x - y),
        ("multiply", |x, y| x * y),
        ("divide", |x, y| x / y),
        ("min", f32::min),
        ("max", f32::max),
        ("difference", |x, y| (x - y).abs()),
    ];
    for (op, fun) in ops {
        for src in [["b_red", "b_green", "b_blue"], ["b_luma", "b_luma", "b_red"], ["one", "b_blue", "b_green"]] {
            let got = drawn(&f, |p, g, l| {
                let c = add(p, g, "color", json!({"color": [hex[0], hex[1], hex[2], 1.0]}));
                let n = add(p, g, "channels", json!({"op": op, "red": src[0], "green": src[1], "blue": src[2], "alpha": if op == "replace" { "a_alpha" } else { "b_alpha" }}));
                connect_comp_nodes(p, g, l, n, 0).unwrap();
                connect_comp_nodes(p, g, c, n, 1).unwrap();
                n
            });
            let of = |s: &str| match s { "b_red" => b[0], "b_green" => b[1], "b_blue" => b[2], "b_luma" => luma(b), _ => 1.0 };
            let mut worst = 0.0f32;
            for (i, c) in codes.iter().enumerate() {
                if got.px[i][3] < 0.999 {
                    continue;
                }
                for k in 0..3 {
                    let want = fun(light(c[k]), of(src[k]));
                    if (0.002..=0.98).contains(&want) {
                        worst = worst.max((got.px[i][k] - want.powf(1.0 / 2.4)).abs())
                    }
                }
            }
            assert!(worst < 0.006, "{op} {src:?}: off by {worst}");
        }
    }
}

/// The blend modes of a merge are their formulas, of every colour with a colour, in the light of the display, over each other and in part.
#[test]
fn a_merge_blends_by_its_formula() {
    let (f, codes) = shot();
    fn dodge(b: f32, s: f32) -> f32 {
        if b <= 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) }
    }
    fn burn(b: f32, s: f32) -> f32 {
        if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) }
    }
    fn hard(b: f32, s: f32) -> f32 {
        if s < 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
    }
    type F = fn(f32, f32) -> f32;
    let modes: [(&str, F); 18] = [
        ("add", |b, s| b + s),
        ("subtract", |b, s| b - s),
        ("multiply", |b, s| b * s),
        ("screen", |b, s| 1.0 - (1.0 - b) * (1.0 - s)),
        ("overlay", |b, s| hard(s, b)),
        ("hard_light", hard),
        ("soft_light", |b, s| {
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            if s <= 0.5 { b - (1.0 - 2.0 * s) * b * (1.0 - b) } else { b + (2.0 * s - 1.0) * (d - b) }
        }),
        ("darken", f32::min),
        ("lighten", f32::max),
        ("difference", |b, s| (b - s).abs()),
        ("exclusion", |b, s| b + s - 2.0 * b * s),
        ("color_dodge", dodge),
        ("color_burn", burn),
        ("linear_burn", |b, s| b + s - 1.0),
        ("linear_light", |b, s| b + 2.0 * s - 1.0),
        ("vivid_light", |b, s| if s < 0.5 { burn(b, 2.0 * s) } else { dodge(b, 2.0 * s - 1.0) }),
        ("pin_light", |b, s| if s < 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) }),
        ("divide", |b, s| b / s.max(1e-4)),
    ];
    let top = [0.62f32, 0.35, 0.18];
    let hex = top.map(|v| if v < 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 });
    let mut said = vec![];
    for (mode, fun) in modes {
        for opacity in [100.0f32, 37.0] {
            let got = drawn(&f, |p, g, l| {
                let c = add(p, g, "color", json!({"color": [hex[0], hex[1], hex[2], 1.0]}));
                let m = add(p, g, "merge", json!({"blend": mode, "opacity": opacity, "mix_in": "light"}));
                wire(p, g, l, m, "bg");
                wire(p, g, c, m, "fg");
                m
            });
            let (mut worst, mut at) = (0.0f32, String::new());
            for (i, c) in codes.iter().enumerate() {
                for k in 0..3 {
                    let b = light(c[k]);
                    let want = b + (fun(b, top[k]) - b) * opacity / 100.0;
                    if (0.004..=0.98).contains(&want) && (0.004..=0.98).contains(&b) {
                        let d = (light(got.px[i][k]) - want).abs();
                        if d > worst {
                            (worst, at) = (d, format!("{b} with {}: {} for {want}", top[k], light(got.px[i][k])));
                        }
                    }
                }
            }
            if worst > 0.012 {
                said.push(format!("{mode} at {opacity}: off by {worst}, {at}"));
            }
        }
    }
    assert!(said.is_empty(), "{}", said.join("\n"));
}
/// Letterbox and crop: the rows and columns that their numbers say.
#[test]
fn bars_and_crops_lie_where_their_numbers_say() {
    let (f, _) = shot();
    for aspect in [2.39f32, 1.85, 4.0 / 3.0, 1.0] {
        let got = drawn(&f, |p, g, _| {
            let w = add(p, g, "color", json!({"color": "#ffffff"}));
            let n = add(p, g, "letterbox", json!({"aspect": aspect, "color": "#000000"}));
            connect_comp_nodes(p, g, w, n, 0).unwrap();
            n
        });
        let lit: Vec<(u32, u32)> = (0..W * H).filter(|i| got.px[*i as usize][1] > 0.5).map(|i| (i % W, i / W)).collect();
        let (x0, x1) = (lit.iter().map(|p| p.0).min().unwrap() as f32, lit.iter().map(|p| p.0).max().unwrap() as f32 + 1.0);
        let (y0, y1) = (lit.iter().map(|p| p.1).min().unwrap() as f32, lit.iter().map(|p| p.1).max().unwrap() as f32 + 1.0);
        let (w, h) = (W as f32, H as f32);
        let (iw, ih) = if aspect > w / h { (w, w / aspect) } else { (h * aspect, h) };
        let want = [(w - iw) / 2.0, (w + iw) / 2.0, (h - ih) / 2.0, (h + ih) / 2.0];
        for (a, b) in [x0, x1, y0, y1].into_iter().zip(want) {
            assert!((a - b).abs() <= 0.6, "{aspect}: {x0} to {x1}, {y0} to {y1}, not {want:?}");
        }
    }
    for c in [[0.1f32, 0.0, 0.0, 0.0], [0.0, 0.25, 0.0, 0.0], [0.0, 0.0, 0.4, 0.0], [0.0, 0.0, 0.0, 0.3], [0.2, 0.1, 0.05, 0.5]] {
        let got = drawn(&f, |p, g, _| {
            let w = add(p, g, "color", json!({"color": "#ffffff"}));
            let n = add(p, g, "crop", json!({"left": c[0], "top": c[1], "right": c[2], "bottom": c[3]}));
            connect_comp_nodes(p, g, w, n, 0).unwrap();
            n
        });
        for y in 0..H {
            for x in 0..W {
                let (u, v) = ((x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32);
                let inside = u > c[0] && u < 1.0 - c[2] && v > c[1] && v < 1.0 - c[3];
                let edge = [(u - c[0]) * W as f32, (1.0 - c[2] - u) * W as f32, (v - c[1]) * H as f32, (1.0 - c[3] - v) * H as f32].iter().any(|d| d.abs() < 1.0);
                assert!(edge || (got.px[(y * W + x) as usize][3] > 0.5) == inside, "{c:?} at {x},{y}");
            }
        }
    }
}
