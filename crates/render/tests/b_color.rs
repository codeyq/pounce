//! Tools of the grade against their formulas (tier B of color): mixers of nodes, the RGB mixer, the HDR wheels. Values as they are go in and come out
//! (bypass, Rec.709), the formulas are written out here.
mod common;
use common::*;
use pn_base::*;
use pn_model::*;
use pn_render::*;
use serde_json::{Value, json};
use std::sync::Arc;

const W: u32 = 192;
const H: u32 = 108;
type C = [f64; 3];
#[derive(Default)]
struct Graph {
    g: Grade,
    next: Id,
}
impl Graph {
    fn add(&mut self, kind: NodeType, inputs: &[Id], v: Value) -> Id {
        self.next += 1;
        let mut n = Node { id: self.next, kind, inputs: inputs.to_vec(), ..Default::default() };
        let s = n.schema();
        for (k, x) in v.as_object().unwrap() {
            n.params.set_json(s, k, x, None).unwrap_or_else(|e| panic!("{k}: {e:#}"));
        }
        self.g.nodes.push(n);
        self.g.output = self.next;
        self.next
    }
    fn node(&mut self, v: Value) -> Id {
        self.add(NodeType::Corrector, &[0], v)
    }
}
fn of(f: impl FnOnce(&mut Graph)) -> Grade {
    let mut g = Graph::default();
    f(&mut g);
    g.g
}
/// `key`: the key of a node instead of the picture. `working`: where the nodes work.
fn raw(g: &Grade, pic: &Pic, key: Option<Id>) -> Pic {
    let mut s = Setup::space(W, H, "rec709");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    s.clip.grade = Some(Arc::new(g.clone()));
    let clip = s.clip.id;
    let (p, q) = s.build();
    let f = frame_rgba(pic);
    render_at(&p, &q, Time::ZERO, &RenderOpts { key: key.map(|n| (clip, n)), ..opts(W, H) }, &move |_: &Need| Some(f.clone()))
}
fn one(v: &Value, pic: &Pic) -> Pic {
    raw(&of(|g| drop(g.node(v.clone()))), pic, None)
}
/// Ramps of every channel against each other, within the signal.
fn ramps() -> Pic {
    Pic::from_fn(W as usize, H as usize, |_, _, x, y| {
        let (u, v) = ((x as f32 + 0.5) / W as f32, (y as f32 + 0.5) / H as f32);
        [0.02 + 0.96 * u, 0.02 + 0.96 * (u * 3.0).fract(), 0.05 + 0.9 * ((u + v * 2.0).fract()), 1.0]
    })
}
fn rgb(p: &[f32; 4]) -> C {
    [p[0] as f64, p[1] as f64, p[2] as f64]
}
fn luma(c: C) -> f64 {
    0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2]
}
/// Every pixel against a formula of what the pictures have there; `unsure` ones are left out, and not many may be.
fn held(got: &Pic, from: &[&Pic], tol: f64, what: &str, f: impl Fn(&[C]) -> Option<C>) {
    let mut seen = 0;
    for (i, g) in got.px.iter().enumerate() {
        let at: Vec<C> = from.iter().map(|p| rgb(&p.px[i])).collect();
        let Some(want) = f(&at) else { continue };
        seen += 1;
        for k in 0..3 {
            // (what lies beyond the signal is cut off at its ends)
            let (g, w) = (g[k] as f64, want[k]);
            let light = |v: f64| v.signum() * v.abs().powf(2.4);
            // (a code of little light beside much of it is many steps: the light is compared there, with a share of the pixel's most)
            let same = (g - w).abs() < tol || (light(g) - light(w)).abs() < (3e-3 * at[0].iter().fold(0.0f64, |m, v| m.max(light(*v)))).max(2e-5);
            assert!(same || (g.clamp(0.0, 1.0) - w.clamp(0.0, 1.0)).abs() < tol && !(0.0..=1.0).contains(&w), "{what}: {at:?}.{k} became {g:.4}, not {w:.4}");
        }
    }
    assert!(seen * 2 > got.px.len(), "{what}: {seen} of {}", got.px.len());
}
// -------------------------------------------------------------------- mixers (color-parallel-layer)
fn each(b: C, s: C, f: impl Fn(f64, f64) -> f64) -> C {
    [0, 1, 2].map(|i| f(b[i], s[i]))
}
fn lum(c: C) -> f64 {
    0.3 * c[0] + 0.59 * c[1] + 0.11 * c[2]
}
fn sat(c: C) -> f64 {
    c.iter().fold(f64::MIN, |a, b| a.max(*b)) - c.iter().fold(f64::MAX, |a, b| a.min(*b))
}
fn set_lum(c: C, l: f64) -> C {
    let c = c.map(|v| v + l - lum(c));
    let (l, n, x) = (lum(c), c.iter().fold(f64::MAX, |a, b| a.min(*b)), c.iter().fold(f64::MIN, |a, b| a.max(*b)));
    let c = if n < 0.0 { c.map(|v| l + (v - l) * l / (l - n)) } else { c };
    if x > 1.0 { c.map(|v| l + (v - l) * (1.0 - l) / (x - l)) } else { c }
}
fn set_sat(c: C, s: f64) -> C {
    let n = c.iter().fold(f64::MAX, |a, b| a.min(*b));
    if sat(c) > 0.0 { c.map(|v| (v - n) * s / sat(c)) } else { [0.0; 3] }
}
fn dodge(b: f64, s: f64) -> f64 {
    if b <= 0.0 { 0.0 } else if s >= 1.0 { 1.0 } else { (b / (1.0 - s)).min(1.0) }
}
fn burn(b: f64, s: f64) -> f64 {
    if b >= 1.0 { 1.0 } else if s <= 0.0 { 0.0 } else { 1.0 - ((1.0 - b) / s).min(1.0) }
}
fn hard(b: f64, s: f64) -> f64 {
    if s < 0.5 { 2.0 * b * s } else { 1.0 - 2.0 * (1.0 - b) * (1.0 - s) }
}
/// Of the lower and the upper picture. None: there is a step, and rounding says on which side.
fn blended(mode: &str, b: C, s: C) -> Option<C> {
    let any = |g: &dyn Fn(f64, f64) -> bool| (0..3).any(|k| g(b[k], s[k]));
    let steep = match mode {
        "color_dodge" => any(&|b, s| s > 0.94 || b < 6e-3 && s > 0.5),
        "color_burn" => any(&|b, s| s < 0.06 || b > 0.994 && s < 0.5),
        "vivid_light" => any(&|_, s| !(0.03..=0.97).contains(&s)),
        "divide" => any(&|_, s| s < 0.06),
        "hue" => sat(s) < 0.03,
        "saturation" => sat(b) < 0.03,
        _ => false,
    };
    (!steep).then(|| match mode {
        "normal" => s,
        "add" => each(b, s, |b, s| b + s),
        "subtract" => each(b, s, |b, s| b - s),
        "multiply" => each(b, s, |b, s| b * s),
        "screen" => each(b, s, |b, s| 1.0 - (1.0 - b) * (1.0 - s)),
        "overlay" => each(b, s, |b, s| hard(s, b)),
        "soft_light" => each(b, s, |b, s| {
            let d = if b <= 0.25 { ((16.0 * b - 12.0) * b + 4.0) * b } else { b.sqrt() };
            if s <= 0.5 { b - (1.0 - 2.0 * s) * b * (1.0 - b) } else { b + (2.0 * s - 1.0) * (d - b) }
        }),
        "hard_light" => each(b, s, hard),
        "darken" => each(b, s, f64::min),
        "lighten" => each(b, s, f64::max),
        "difference" => each(b, s, |b, s| (b - s).abs()),
        "exclusion" => each(b, s, |b, s| b + s - 2.0 * b * s),
        "color_dodge" => each(b, s, dodge),
        "color_burn" => each(b, s, burn),
        "linear_burn" => each(b, s, |b, s| b + s - 1.0),
        "linear_light" => each(b, s, |b, s| b + 2.0 * s - 1.0),
        "vivid_light" => each(b, s, |b, s| if s < 0.5 { burn(b, 2.0 * s) } else { dodge(b, 2.0 * s - 1.0) }),
        "pin_light" => each(b, s, |b, s| if s < 0.5 { b.min(2.0 * s) } else { b.max(2.0 * s - 1.0) }),
        "hue" => set_lum(set_sat(s, sat(b)), lum(b)),
        "saturation" => set_lum(set_sat(b, sat(s)), lum(b)),
        "color" => set_lum(s, lum(b)),
        "luminosity" => set_lum(b, lum(s)),
        "divide" => each(b, s, |b, s| b / s.max(1e-4)),
        _ => panic!("no formula for {mode}"),
    })
}
/// The channels of a picture in another order: a second ramp in every channel, independent of the first.
fn turned() -> Value {
    json!({"mix_r": [0, 0, 1], "mix_g": [1, 0, 0], "mix_b": [0, 1, 0]})
}
/// color-parallel-layer, criterion: a layer mixer of two inputs is the formula of every blend mode on ramps, at opacity 1 and 0.37.
#[test]
fn layers_equal_their_formulas_in_every_blend_mode() {
    let low = ramps();
    let up = one(&turned(), &low);
    held(&up, &[&low], 2e-3, "channels in another order", |c| Some([c[0][2], c[0][0], c[0][1]]));
    let mut modes = 0;
    for mode in schemas::BLEND_MODES.iter().filter(|m| !m.starts_with("stencil")) {
        for opacity in [1.0, 0.37] {
            let got = raw(
                &of(|g| {
                    let (a, b) = (g.node(json!({})), g.node(turned()));
                    g.add(NodeType::Layer, &[a, b], json!({"blend": mode, "opacity": opacity}));
                }),
                &low,
                None,
            );
            held(&got, &[&low, &up], 4e-3, &format!("{mode} at {opacity}"), |c| {
                let m = blended(mode, c[0], c[1])?;
                Some(each(c[0], m, |b, m| b + (m - b) * opacity))
            });
            modes += 1;
        }
    }
    assert!(modes >= 44, "{modes}");
}
/// Priority of two, four and seven inputs, each with a key of its own (a ramp of brightness): the upper one lies over what is below by its key and the opacity.
#[test]
fn the_upper_layer_covers_by_its_key() {
    let pic = ramps();
    let looks: Vec<Value> = (0..7).map(|i| json!({"exposure": 0.3 * i as f64 - 0.8, "qual_on": i > 0, "qual_mode": "luma", "qual_lum": [0.1 + 0.1 * i as f64, 1.0, 0.3, 0.0]})).collect();
    for n in [2usize, 4, 7] {
        for opacity in [1.0, 0.6] {
            let build = |g: &mut Graph| {
                let v: Vec<Id> = looks[..n].iter().map(|l| g.node(l.clone())).collect();
                g.add(NodeType::Layer, &v, json!({"opacity": opacity}));
                v
            };
            let mut ids = vec![];
            let g = of(|g| ids = build(g));
            let got = raw(&g, &pic, None);
            let alone: Vec<Pic> = looks[..n].iter().map(|l| one(l, &pic)).collect();
            let keys: Vec<Pic> = ids.iter().map(|i| raw(&g, &pic, Some(*i))).collect();
            let all: Vec<&Pic> = alone.iter().chain(&keys).collect();
            held(&got, &all, 5e-3, &format!("{n} layers at {opacity}"), |c| Some((1..n).fold(c[0], |s, i| each(s, c[i], |s, x| s + (x - s) * c[n + i][0] * opacity))));
        }
    }
}
/// Parallel inputs are added to their mean, in the share that the opacity says from the first of them.
#[test]
fn parallel_inputs_are_their_mean() {
    let pic = ramps();
    for n in [2usize, 3, 4, 5, 9] {
        let looks: Vec<Value> = (0..n).map(|i| json!({"gain": [1.0 - 0.06 * i as f64, 0.9, 0.8 + 0.03 * i as f64, 1.0], "offset": [0.01 * i as f64, 0.0, 0.0, 0.0]})).collect();
        let alone: Vec<Pic> = looks.iter().map(|l| one(l, &pic)).collect();
        for opacity in [1.0, 0.35] {
            let got = raw(
                &of(|g| {
                    let v: Vec<Id> = looks.iter().map(|l| g.node(l.clone())).collect();
                    g.add(NodeType::Parallel, &v, json!({"opacity": opacity}));
                }),
                &pic,
                None,
            );
            held(&got, &alone.iter().collect::<Vec<_>>(), 3e-3, &format!("{n} branches at {opacity}"), |c| {
                let mean = [0, 1, 2].map(|k| c.iter().map(|c| c[k]).sum::<f64>() / n as f64);
                Some(each(c[0], mean, |f, m| f + (m - f) * opacity))
            });
        }
    }
}
// -------------------------------------------------------------------- RGB mixer (color-rgb-mixer)
/// Output is the matrix; monochrome the weights of red; with the luminance preserved the luma of every pixel is what it was, within one step of 8 bits; both
/// together are the weights, as many of them as make one.
#[test]
fn the_mixer_is_its_matrix() {
    let pic = ramps();
    let rows = [[0.7, 0.2, 0.1], [-0.15, 1.1, 0.05], [0.1, 0.3, 0.6]];
    let v = json!({"mix_r": rows[0], "mix_g": rows[1], "mix_b": rows[2]});
    let dot = |r: [f64; 3], c: C| (0..3).map(|k| r[k] * c[k]).sum::<f64>();
    held(&one(&v, &pic), &[&pic], 2e-3, "the matrix", |c| Some(rows.map(|r| dot(r, c[0]))));
    let mut keep = v.clone();
    keep["mix_preserve"] = json!(true);
    held(&one(&keep, &pic), &[&pic], 2e-3, "the matrix with its luma", |c| {
        let m = rows.map(|r| dot(r, c[0]));
        Some(m.map(|x| x + luma(c[0]) - luma(m)))
    });
    let got = one(&keep, &pic);
    for (a, b) in pic.px.iter().zip(&got.px).filter(|(_, b)| rgb(b).iter().all(|v| (0.001..0.999).contains(v))) {
        assert!((luma(rgb(a)) - luma(rgb(b))).abs() < 1.0 / 255.0, "{a:?} and {b:?}");
    }
    for weights in [[0.5, 0.3, 0.2], [0.2, 0.9, 0.3], [1.0, -0.2, 0.1]] {
        let mono = json!({"mix_r": weights, "mix_mono": true});
        held(&one(&mono, &pic), &[&pic], 2e-3, &format!("monochrome {weights:?}"), |c| Some([dot(weights, c[0]); 3]));
        let both = json!({"mix_r": weights, "mix_mono": true, "mix_preserve": true});
        let sum: f64 = weights.iter().sum();
        held(&one(&both, &pic), &[&pic], 2e-3, &format!("monochrome {weights:?}, as light as it was"), |c| Some([dot(weights, c[0]) / sum; 3]));
    }
}
// -------------------------------------------------------------------- HDR wheels (color-hdr-wheels)
fn smooth(x: f64) -> f64 {
    let x = x.clamp(0.0, 1.0);
    x * x * (3.0 - 2.0 * x)
}
/// The code of a light, on either side of nothing.
fn code(l: f64) -> f64 {
    l.signum() * l.abs().powf(1.0 / 2.4)
}
/// Stops of each channel that a place of a wheel and its exposure are.
fn wheel(v: [f64; 4]) -> C {
    let (r, a) = (v[0].hypot(v[1]), v[1].atan2(v[0]));
    [0, 1, 2].map(|c| r * (a - c as f64 * std::f64::consts::TAU / 3.0).cos() + v[2])
}
/// Every wheel: balance and exposure as stops of light, saturation about the luminance, as much as the tone lies in its zone: none on the other side of its
/// limit, all of it beyond the limit and half of the falloff on either side of it, smoothly between. Limits and falloff as they come, and others.
#[test]
fn wheels_are_stops_in_their_zones() {
    let pic = ramps();
    let zones = [("hdr_black", false, 0), ("hdr_dark", false, 1), ("hdr_shadow", false, 2), ("hdr_light", true, 0), ("hdr_high", true, 1), ("hdr_spec", true, 2)];
    let mut seen = 0;
    for (dark, light, falloff) in [([-4.0, -1.5, 1.0], [-1.0, 1.5, 4.0], 0.75), ([-5.0, -2.5, -0.5], [-3.0, -0.5, 1.0], 2.0), ([-3.0, 0.0, 1.5], [-2.0, 0.0, 1.5], 0.25)] {
        for (id, above, n) in zones {
            for v in [[0.0, 0.0, 0.6, 1.0], [0.18, -0.1, 0.0, 1.0], [0.0, 0.0, 0.0, 1.6], [-0.1, 0.08, 0.3, 0.5]] {
                // (what falls by more than there is room for within the falloff would turn tones around and is made wider: `zones`' own tests)
                let room = (falloff * 0.85 / 0.75 / 0.8f64).min(1.0);
                let v = [v[0] * room, v[1] * room, v[2] * room, v[3]];
                let g = json!({id: v, "hdr_ranges": [dark[0], dark[1], dark[2], falloff], "hdr_ranges2": [light[0], light[1], light[2], 0.0]});
                let at = if above { light[n] } else { dark[n] };
                held(&one(&g, &pic), &[&pic], 4e-3, &format!("{g}"), |c| {
                    let l = c[0].map(|v: f64| v.max(0.0).powf(2.4));
                    let x = (luma(l).max(1e-7) / 0.18).log2();
                    let step = smooth((x - at + falloff) / (2.0 * falloff));
                    let w = if above { step } else { 1.0 - step };
                    let stops = wheel(v).map(|s| s * w);
                    let l = [0, 1, 2].map(|k| l[k] * stops[k].exp2());
                    let y = luma(l);
                    Some(l.map(|x| code(y + (x - y) * (1.0 + (v[3] - 1.0) * w))))
                });
                seen += 1;
            }
        }
    }
    assert_eq!(seen, 72);
    // and of everything
    for v in [[0.2, 0.1, -0.4, 1.0], [0.0, 0.0, 0.5, 0.3]] {
        held(&one(&json!({"hdr_global": v}), &pic), &[&pic], 4e-3, "global", |c| {
            let s = wheel(v);
            let l = c[0].map(|v: f64| v.max(0.0).powf(2.4));
            let l = [0, 1, 2].map(|k| l[k] * s[k].exp2());
            let y = luma(l);
            Some(l.map(|x| code(y + (x - y) * v[3])))
        });
    }
}
/// Two wheels that meet at one limit are the whole of it: what the one takes the other leaves, at every tone.
#[test]
fn zones_that_meet_at_a_limit_add_up() {
    let pic = ramps();
    for at in [-3.0, -1.0, 0.5] {
        for falloff in [0.3, 0.75, 2.5] {
            let v = [0.05, 0.03, 0.2, 1.0];
            let g = json!({"hdr_shadow": v, "hdr_light": v, "hdr_ranges": [-4.0, -1.5, at, falloff], "hdr_ranges2": [at, 1.5, 4.0, 0.0]});
            let (both, all) = (one(&g, &pic), one(&json!({"hdr_global": v}), &pic));
            assert!(max_diff(&both, &all) < 4e-3, "{at} {falloff}: {}", max_diff(&both, &all));
        }
    }
}
// -------------------------------------------------------------------- keys (color-key-mixer)
fn erf(x: f64) -> f64 {
    // Abramowitz and Stegun 7.1.26
    let t = 1.0 / (1.0 + 0.3275911 * x.abs());
    let y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * (-x * x).exp();
    y * x.signum()
}
fn key(pic: &Pic, v: &Value) -> Pic {
    let mut id = 0;
    let g = of(|g| id = g.node(v.clone()));
    raw(&g, pic, Some(id))
}
/// color-key-mixer, criterion: the key of a node is what limits it, multiplied: the key that it is given, its qualifier, its window; then its gain and offset, and the
/// other way round where that is said. On ramps.
#[test]
fn a_key_is_the_product_of_what_limits_it() {
    let pic = ramps();
    let (a, b) = (json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.3, 1.0, 0.3, 0.0]}), json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.0, 0.7, 0.0, 0.4]}));
    let window = |g: &mut Graph, id: Id| {
        let ws = schemas::window();
        let mut w = Window { id: id + 1000, kind: WindowType::Circle, ..Default::default() };
        w.params.set(ws, "size", [0.3, 0.3, 0.0, 0.0], None).unwrap();
        w.params.set(ws, "softness", [0.2; 4], None).unwrap();
        g.g.nodes.iter_mut().find(|n| n.id == id).unwrap().windows.push(w);
    };
    let (ka, kb) = (key(&pic, &a), key(&pic, &b));
    let mut id = 0;
    let only = of(|g| {
        id = g.node(json!({}));
        window(g, id)
    });
    let kw = raw(&only, &pic, Some(id));
    let spread = |p: &Pic| p.px.iter().filter(|p| (0.1..0.9).contains(&p[0])).count();
    assert!(spread(&ka) > 2000 && spread(&kb) > 2000 && spread(&kw) > 500, "ramps: {} {} {}", spread(&ka), spread(&kb), spread(&kw));
    for (gain, offset, invert) in [(1.0, 0.0, false), (0.6, 0.15, false), (1.6, -0.2, true), (1.0, 0.0, true), (0.0, 0.4, false)] {
        for with_window in [false, true] {
            let mut id = 0;
            let g = of(|g| {
                let x = g.node(a.clone());
                let mut v = b.clone();
                (v["key_gain"], v["key_offset"], v["key_invert"]) = (json!(gain), json!(offset), json!(invert));
                id = g.node(v);
                g.g.nodes.iter_mut().find(|n| n.id == id).unwrap().key_in = x;
                if with_window {
                    window(g, id)
                }
            });
            held(&raw(&g, &pic, Some(id)), &[&ka, &kb, &kw], 5e-3, &format!("gain {gain}, offset {offset}, inverted {invert}, window {with_window}"), |c| {
                let k = (c[0][0] * c[1][0] * if with_window { c[2][0] } else { 1.0 } * gain + offset).clamp(0.0, 1.0);
                Some([if invert { 1.0 - k } else { k }; 3])
            });
        }
    }
}
/// color-key-mixer, "combine keys": the key that is connected and the node's own one (of qualifier and window, the whole picture without) are multiplied, added,
/// subtracted, or the larger or the smaller of them is taken; gain, offset and "inverted" come after; also where the key is blurred, and handed on through a node
/// that does nothing else.
#[test]
fn two_keys_become_one() {
    let pic = ramps();
    // (both are in between at the same places)
    let (a, b) = (json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.8, 1.0, 0.65, 0.0]}), json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.0, 0.25, 0.0, 0.6]}));
    let (ka, kb) = (key(&pic, &a), key(&pic, &b));
    let join = |how: &str, own: f64, given: f64| match how {
        "add" => (own + given).min(1.0),
        "subtract" => (own - given).max(0.0),
        "max" => own.max(given),
        "min" => own.min(given),
        _ => own * given,
    };
    let mut apart = std::collections::BTreeSet::new();
    for how in schemas::KEY_COMBINE {
        for (gain, offset, invert) in [(1.0, 0.0, false), (0.6, 0.15, true)] {
            for own in [true, false] {
                let mut id = 0;
                let g = of(|g| {
                    let x = g.node(a.clone());
                    let mut v = if own { b.clone() } else { json!({}) };
                    (v["key_gain"], v["key_offset"], v["key_invert"], v["key_combine"]) = (json!(gain), json!(offset), json!(invert), json!(how));
                    id = g.node(v);
                    g.g.nodes.iter_mut().find(|n| n.id == id).unwrap().key_in = x;
                });
                let got = raw(&g, &pic, Some(id));
                held(&got, &[&ka, &kb], 5e-3, &format!("{how}, gain {gain}, offset {offset}, inverted {invert}, own {own}"), |c| {
                    let k = (join(how, if own { c[1][0] } else { 1.0 }, c[0][0]) * gain + offset).clamp(0.0, 1.0);
                    Some([if invert { 1.0 - k } else { k }; 3])
                });
                if own && !invert {
                    apart.insert((got.px.iter().map(|p| p[0] as f64).sum::<f64>()).round() as i64);
                }
            }
        }
        // the same key, when it is finished before the node (it is blurred, hardly)
        let mut id = 0;
        let g = of(|g| {
            let x = g.node(a.clone());
            let mut v = b.clone();
            (v["key_combine"], v["key_blur"], v["exposure"]) = (json!(how), json!(0.05), json!(1));
            id = g.node(v);
            g.g.nodes.iter_mut().find(|n| n.id == id).unwrap().key_in = x;
        });
        held(&raw(&g, &pic, Some(id)), &[&ka, &kb], 0.02, &format!("{how}, blurred"), |c| Some([join(how, c[1][0], c[0][0]); 3]));
    }
    assert_eq!(apart.len(), 5, "five ways: {apart:?}");
    // without a key that is connected there is nothing to combine with
    for how in schemas::KEY_COMBINE {
        let mut v = b.clone();
        v["key_combine"] = json!(how);
        held(&key(&pic, &v), &[&kb], 1e-4, &format!("{how} alone"), |c| Some([c[0][0]; 3]));
    }
    // a key that goes through a node which only turns it round: what is read there is the outside
    let mut id = 0;
    let g = of(|g| {
        let x = g.node(a.clone());
        let y = g.node(json!({"key_invert": true}));
        g.g.nodes.iter_mut().find(|n| n.id == y).unwrap().key_in = x;
        id = g.node(json!({"exposure": 1}));
        g.g.nodes.iter_mut().find(|n| n.id == id).unwrap().key_in = y;
    });
    held(&raw(&g, &pic, Some(id)), &[&ka], 5e-3, "outside, handed on", |c| Some([1.0 - c[0][0]; 3]));
}
/// The blur of a key is a Gaussian of half its radius (pixels of the timeline).
#[test]
fn a_blurred_key_is_a_gaussian() {
    let pic = Pic::from_fn(W as usize, H as usize, |_, _, x, _| if (x as usize) < W as usize / 2 { [0.2, 0.2, 0.2, 1.0] } else { [0.8, 0.8, 0.8, 1.0] });
    for radius in [4.0, 10.0, 30.0] {
        let k = key(&pic, &json!({"qual_on": true, "qual_mode": "luma", "qual_lum": [0.5, 1.0, 0.0, 0.0], "key_blur": radius}));
        let sigma = radius * 0.5;
        for x in 10..W as usize - 10 {
            let want = 0.5 * (1.0 + erf((x as f64 + 0.5 - W as f64 / 2.0) / sigma / std::f64::consts::SQRT_2));
            let got = k.at(x, H as usize / 2)[0] as f64;
            assert!((got - want).abs() < 0.012, "radius {radius} at {x}: {got:.4}, not {want:.4}");
        }
    }
}
// -------------------------------------------------------------------- windows that are tracked (color-roto)
/// What is keyed by hand lies on top of the track: the centre is the sum, frame by frame, the size is multiplied, the angle added.
#[test]
fn keys_of_a_window_lie_on_its_track() {
    let pic = Pic::flat(W as usize, H as usize, [0.5, 0.5, 0.5, 1.0]);
    let ws = schemas::window();
    let rate = Setup::space(W, H, "rec709").build().1.rate;
    // the track, and by hand
    let (track, hand) = (|f: f32| [0.004 * f, -0.002 * f], |f: f32| [0.1 - 0.003 * f, 0.02 + 0.001 * f]);
    let at = |keyed: bool, frame: i64| {
        let mut n = Node { id: 5, ..Default::default() };
        let mut w = Window { id: 77, kind: WindowType::Circle, ..Default::default() };
        let set = |w: &mut Window, id: &str, v: [f32; 4], f: Option<i64>| match f {
            Some(f) => w.params.add_key(ws, id, Keyframe { v, ..Keyframe::new(rate.from_frame(f), 0.0) }).unwrap(),
            None => w.params.set(ws, id, v, None).unwrap(),
        };
        if keyed {
            for f in [0i64, 20] {
                let (t, h, k) = (track(f as f32), hand(f as f32), f as f32);
                set(&mut w, "track_pos", [t[0], t[1], 0.0, 0.0], Some(f));
                set(&mut w, "center", [0.4 + h[0], 0.5 + h[1], 0.0, 0.0], Some(f));
                set(&mut w, "track_scale", [1.0 + 0.01 * k, 1.0 + 0.01 * k, 0.0, 0.0], Some(f));
            }
            set(&mut w, "size", [0.16, 0.16, 0.0, 0.0], None);
        } else {
            let f = frame as f32;
            set(&mut w, "center", [0.4 + hand(f)[0] + track(f)[0], 0.5 + hand(f)[1] + track(f)[1], 0.0, 0.0], None);
            set(&mut w, "size", [0.16 * (1.0 + 0.01 * f), 0.16 * (1.0 + 0.01 * f), 0.0, 0.0], None);
        }
        set(&mut w, "softness", [0.05; 4], None);
        n.windows.push(w);
        let mut s = Setup::space(W, H, "rec709");
        s.p.color.defaults.mode = PipelineMode::Bypass;
        s.clip.grade = Some(Arc::new(Grade { output: 5, nodes: vec![n], ..Default::default() }));
        let clip = s.clip.id;
        let (p, q) = s.build();
        let f = frame_rgba(&pic);
        render_at(&p, &q, rate.from_frame(frame), &RenderOpts { key: Some((clip, 5)), ..opts(W, H) }, &move |_: &Need| Some(f.clone()))
    };
    // where it lies: the middle of what is in the key, and how much that is
    let place = |p: &Pic| -> [f64; 3] {
        let (mut x, mut y, mut n) = (0.0, 0.0, 0.0);
        for (i, c) in p.px.iter().enumerate() {
            x += c[0] as f64 * (i % W as usize) as f64;
            y += c[0] as f64 * (i / W as usize) as f64;
            n += c[0] as f64;
        }
        [x / n, y / n, n]
    };
    for frame in 0..=20 {
        let (a, b) = (at(true, frame), at(false, frame));
        let d = max_diff(&a, &b);
        assert!(d < 8e-3, "frame {frame}: {d}: {:.2?} and {:.2?}", place(&a), place(&b));
    }
    assert!(max_diff(&at(true, 0), &at(true, 15)) > 0.5, "it moves");
}
// -------------------------------------------------------------------- paths (key-paths)
/// A clip on a Bézier path in the picture: in the rendered frames its middle is on the curve, as far along it as its time says, at an even speed.
#[test]
fn a_clip_is_where_its_path_says() {
    let cv = schemas::clip_video();
    let mut s = Setup::space(384, 216, "rec709");
    let rate = s.rate;
    s.clip.video.set(cv, "zoom", [0.12, 0.12, 0.0, 0.0], None).unwrap();
    // three places, 40 frames apart, with arms
    let (f, places) = (|n: i64| rate.from_frame(n), [[-110.0f32, 30.0], [0.0, -50.0], [115.0, 40.0]]);
    for (i, v) in places.iter().enumerate() {
        let mut k = Keyframe { v: [v[0], v[1], 0.0, 0.0], interp: Interp::Path, ease: [1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0], ..Keyframe::new(f(40 * i as i64), 0.0) };
        // (arms in units of the value: after it and before it)
        k.h = [[45.0, if i == 1 { 0.0 } else { -60.0 }, 0.0, 0.0], [-45.0, if i == 1 { 0.0 } else { -60.0 }, 0.0, 0.0]];
        s.clip.video.add_key(cv, "position", k).unwrap();
    }
    let clip = s.clip.clone();
    let (p, q) = s.build();
    let frame = frame_rgba(&Pic::flat(384, 216, [0.9, 0.9, 0.9, 1.0]));
    let mut way = vec![];
    for n in 0..=80 {
        let pic = render_at(&p, &q, f(n), &opts(384, 216), &{
            let frame = frame.clone();
            move |_: &Need| Some(frame.clone())
        });
        let (mut x, mut y, mut sum) = (0.0f64, 0.0, 0.0);
        for (i, c) in pic.px.iter().enumerate() {
            x += c[1] as f64 * ((i % 384) as f64 + 0.5);
            y += c[1] as f64 * ((i / 384) as f64 + 0.5);
            sum += c[1] as f64;
        }
        let at = [x / sum, y / sum];
        let v = clip.video.value(cv, "position", f(n));
        let want = [192.0 + v[0] as f64, 108.0 + v[1] as f64];
        assert!((at[0] - want[0]).abs() < 0.25 && (at[1] - want[1]).abs() < 0.25, "frame {n}: {at:.2?}, the path has {want:.2?}");
        way.push(at);
    }
    // not along straight lines, and as much way in every frame of a stretch
    let far = |a: [f64; 2], b: [f64; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let straight = far(way[0], way[40]);
    let along: f64 = way[..=40].windows(2).map(|w| far(w[0], w[1])).sum();
    assert!(along > straight * 1.05, "{along} along, {straight} straight");
    for part in [&way[..=40], &way[40..]] {
        let steps: Vec<f64> = part.windows(2).map(|w| far(w[0], w[1])).collect();
        let mean = steps.iter().sum::<f64>() / steps.len() as f64;
        assert!(steps.iter().all(|s| (s / mean - 1.0).abs() < 0.12), "an even speed: {mean:.2}, {steps:.2?}");
    }
}
/// key-paths, auto-orient: a clip that is turned along its path lies on it, at every frame and between two keys; its own rotation is on top; nothing where the
/// position does not move; off as it was.
#[test]
fn a_clip_is_turned_along_its_path() {
    let cv = schemas::clip_video();
    let made = |on: bool, own: f32| {
        let mut s = Setup::space(384, 216, "rec709");
        s.clip.video.set(cv, "zoom", [0.2, 0.06, 0.0, 0.0], None).unwrap();
        s.clip.video.set_f(cv, "rotation", own).unwrap();
        if on {
            s.clip.video.set(cv, "orient", [1.0, 0.0, 0.0, 0.0], None).unwrap();
        }
        s
    };
    let frame = frame_rgba(&Pic::flat(384, 216, [0.9, 0.9, 0.9, 1.0]));
    // the direction of a bar, from its second moments, -90 to 90 degrees; y points down
    let lies = |s: Setup, n: i64| {
        let rate = s.rate;
        let (p, q) = s.build();
        let f = frame.clone();
        let pic = render_at(&p, &q, rate.from_frame(n), &opts(384, 216), &move |_: &Need| Some(f.clone()));
        let (mut sum, mut mid) = (0.0f64, [0.0f64; 2]);
        let at = |i: usize| [(i % 384) as f64 + 0.5, (i / 384) as f64 + 0.5];
        for (i, c) in pic.px.iter().enumerate() {
            sum += c[1] as f64;
            (0..2).for_each(|k| mid[k] += c[1] as f64 * at(i)[k]);
        }
        let mid = mid.map(|v| v / sum);
        let (mut xx, mut xy, mut yy) = (0.0, 0.0, 0.0);
        for (i, c) in pic.px.iter().enumerate() {
            let (w, d) = (c[1] as f64, [at(i)[0] - mid[0], at(i)[1] - mid[1]]);
            (xx, xy, yy) = (xx + w * d[0] * d[0], xy + w * d[0] * d[1], yy + w * d[1] * d[1]);
        }
        (2.0 * xy).atan2(xx - yy).to_degrees() / 2.0
    };
    let apart = |a: f64, b: f64| ((a - b + 90.0).rem_euclid(180.0) - 90.0).abs();
    let rate = made(true, 0.0).rate;
    let path = |s: &mut Setup| {
        for (i, v) in [[-100.0f32, 30.0], [0.0, -50.0], [100.0, 40.0]].iter().enumerate() {
            let mut k = Keyframe { v: [v[0], v[1], 0.0, 0.0], interp: Interp::Path, ease: [1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0], ..Keyframe::new(rate.from_frame(40 * i as i64), 0.0) };
            k.h = [[45.0, if i == 1 { 0.0 } else { -60.0 }, 0.0, 0.0], [-45.0, if i == 1 { 0.0 } else { -60.0 }, 0.0, 0.0]];
            s.clip.video.add_key(cv, "position", k).unwrap();
        }
    };
    let mut turned = vec![];
    for n in [1i64, 12, 25, 39, 41, 60, 78] {
        let mut s = made(true, 0.0);
        path(&mut s);
        // the way that the frames around it take
        let v = |k: i64, f: f64| s.clip.video.value(cv, "position", rate.from_frame(k) + Time((rate.frame_dur().0 as f64 * f) as i64));
        let (a, b) = (v(n, -0.2), v(n, 0.2));
        let want = ((b[1] - a[1]) as f64).atan2((b[0] - a[0]) as f64).to_degrees();
        let got = lies(s, n);
        assert!(apart(got, want) < 1.2, "frame {n}: {got:.1} degrees, the path goes {want:.1}");
        turned.push(want);
        let mut s = made(true, 30.0);
        path(&mut s);
        let got = lies(s, n);
        assert!(apart(got, want + 30.0) < 1.2, "frame {n} with 30 degrees of its own: {got:.1} for {:.1}", want + 30.0);
        let mut s = made(false, 0.0);
        path(&mut s);
        assert!(apart(lies(s, n), 0.0) < 0.3, "off, frame {n}");
    }
    assert!(turned.iter().copied().fold(f64::MIN, f64::max) - turned.iter().copied().fold(f64::MAX, f64::min) > 60.0, "{turned:.0?}");
    // no path, no turn
    assert!(apart(lies(made(true, 0.0), 10), 0.0) < 0.3);
}
// -------------------------------------------------------------------- gamut compression (cm-aces)
/// The formula of the ACES reference gamut compression (1.3) with its published limits, on light of AP1 in ACEScct: patches within the thresholds stay, those that
/// lie outside come in, by how far each channel is from the largest.
#[test]
fn gamut_compression_is_the_formula() {
    let sp = pn_color::space("acescct");
    let (th, li, p) = ([0.815f64, 0.803, 0.88], [1.147f64, 1.264, 1.312], 1.2f64);
    let squeezed = |l: [f64; 3]| {
        let a = l.iter().fold(f64::MIN, |m, v| m.max(*v));
        std::array::from_fn::<f64, 3, _>(|i| {
            let d = (a - l[i]) / a;
            if d <= th[i] {
                return l[i];
            }
            let scale = (li[i] - th[i]) / (((1.0 - th[i]) / (li[i] - th[i])).powf(-p) - 1.0).powf(1.0 / p);
            let x = (d - th[i]) / scale;
            a - (th[i] + scale * x / (1.0 + x.powf(p)).powf(1.0 / p)) * a
        })
    };
    // the largest channel in turn; the others from as much to a fifth below nothing
    let light: Vec<[f64; 3]> = (0..W as usize * H as usize)
        .map(|i| {
            let (x, y) = ((i % W as usize) as f64 / W as f64, (i / W as usize) as f64 / H as f64);
            let (a, k) = (0.05 * 40f64.powf(x), 1.0 - 1.2 * y);
            let mut l = [a * k, a * (1.0 - 1.2 * ((x * 3.0) % 1.0)), a * k];
            l[(i / 7) % 3] = a;
            l
        })
        .collect();
    let pic = Pic::from_fn(W as usize, H as usize, |_, _, x, y| {
        let c = light[y as usize * W as usize + x as usize].map(|v| sp.tf.encode(v) as f32);
        [c[0], c[1], c[2], 1.0]
    });
    let mut s = Setup::space(W, H, "acescct");
    s.p.color.defaults.mode = PipelineMode::Bypass;
    (s.p.color.output, s.p.color.working) = ("acescct".into(), "acescct".into());
    s.clip.fx = vec![effect("gamut_compress", json!({}))];
    let (q, t) = s.build();
    let f = frame_rgba(&pic);
    let got = render_at(&q, &t, Time::ZERO, &opts(W, H), &move |_: &Need| Some(f.clone()));
    let (mut stay, mut came) = (0, 0);
    for (i, g) in got.px.iter().enumerate() {
        let l = light[i];
        let want = squeezed(l);
        let moved = (0..3).any(|k| (want[k] - l[k]).abs() > 1e-9);
        (stay, came) = (stay + !moved as u32, came + moved as u32);
        for k in 0..3 {
            let w = sp.tf.encode(want[k]);
            assert!((g[k] as f64 - w).abs() < 2.5e-3 * w.abs().max(1.0), "{l:?}.{k} became {:.4}, not {w:.4}", g[k]);
        }
    }
    assert!(stay > 2000 && came > 2000, "{stay} stay, {came} move");
}
