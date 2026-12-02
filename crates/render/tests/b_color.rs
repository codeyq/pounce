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
/// The sum: what every branch changes of the picture they all begin at, added to it; that picture is the source, or the node in front of the branches,
/// wherever they come together again. A branch that changes nothing adds nothing.
#[test]
fn parallel_branches_add_up_what_they_change() {
    let pic = ramps();
    let first = json!({"gain": [0.8, 0.9, 1.0, 1.0], "offset": [0.02, 0.0, 0.01, 0.0]});
    for (n, front) in [2usize, 3, 4, 5, 9].into_iter().flat_map(|n| [(n, false), (n, true)]) {
        let looks: Vec<Value> = (0..n).map(|i| json!({"gain": [1.0 - 0.03 * i as f64, 0.97, 0.95 + 0.01 * i as f64, 1.0], "offset": [0.005 * i as f64, 0.004, 0.0, 0.0]})).collect();
        let base = if front { one(&first, &pic) } else { pic.clone() };
        let chain = |l: &Value| {
            if front {
                raw(
                    &of(|g| {
                        let a = g.node(first.clone());
                        g.add(NodeType::Corrector, &[a], l.clone());
                    }),
                    &pic,
                    None,
                )
            } else {
                one(l, &pic)
            }
        };
        let alone: Vec<Pic> = looks.iter().map(chain).collect();
        for opacity in [1.0, 0.35] {
            let got = raw(
                &of(|g| {
                    let a = if front { g.node(first.clone()) } else { 0 };
                    let v: Vec<Id> = looks.iter().map(|l| g.add(NodeType::Corrector, &[a], l.clone())).collect();
                    g.add(NodeType::Parallel, &v, json!({"opacity": opacity, "join": "sum"}));
                }),
                &pic,
                None,
            );
            let all: Vec<&Pic> = [&base].into_iter().chain(&alone).collect();
            held(&got, &all, 4e-3, &format!("{n} branches at {opacity}, front {front}"), |c| {
                let sum = [0, 1, 2].map(|k| c[1..].iter().map(|x| x[k] - c[0][k]).sum::<f64>());
                Some(each(c[0], sum, |f, s| f + s * opacity))
            });
        }
    }
    // a branch that is a wire, and one that is off; two nodes in one branch
    let (a, b) = (json!({"offset": [0.04, 0.0, -0.02, 0.0]}), json!({"offset": [0.0, 0.05, 0.01, 0.0]}));
    let got = raw(
        &of(|g| {
            let f = g.node(first.clone());
            let (x, y) = (g.add(NodeType::Corrector, &[f], a.clone()), g.add(NodeType::Corrector, &[f], json!({"exposure": 1.0})));
            g.g.node_mut(y).unwrap().enabled = false;
            let z = g.add(NodeType::Corrector, &[x], b.clone());
            let w = g.add(NodeType::Corrector, &[f], b.clone());
            g.add(NodeType::Parallel, &[f, z, y, w], json!({"join": "sum"}));
        }),
        &pic,
        None,
    );
    held(&got, &[&one(&first, &pic)], 4e-3, "a wire, one that is off, two in a row", |c| Some([c[0][0] + 0.04, c[0][1] + 0.1, c[0][2]]));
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
/// Oklab, written out: light of Rec.709 to lightness and the hue plane, and back.
fn oklab(l: C) -> C {
    let c = [0.4122214708 * l[0] + 0.5363325363 * l[1] + 0.0514459929 * l[2], 0.2119034982 * l[0] + 0.6806995451 * l[1] + 0.1073969566 * l[2], 0.0883024619 * l[0] + 0.2817188376 * l[1] + 0.6299787005 * l[2]].map(f64::cbrt);
    [0.2104542553 * c[0] + 0.7936177850 * c[1] - 0.0040720468 * c[2], 1.9779984951 * c[0] - 2.4285922050 * c[1] + 0.4505937099 * c[2], 0.0259040371 * c[0] + 0.7827717662 * c[1] - 0.8086757660 * c[2]]
}
fn from_oklab(q: C) -> C {
    let c = [q[0] + 0.3963377774 * q[1] + 0.2158037573 * q[2], q[0] - 0.1055613458 * q[1] - 0.0638541728 * q[2], q[0] - 0.0894841775 * q[1] - 1.2914855480 * q[2]].map(|v| v * v * v);
    [4.0767416621 * c[0] - 3.3077115913 * c[1] + 0.2309699292 * c[2], -1.2684380046 * c[0] + 2.6097574011 * c[1] - 0.3413193965 * c[2], -0.0041960863 * c[0] - 0.7034186147 * c[1] + 1.7076147010 * c[2]]
}
/// Weights of the six zones at a tone, each limit a smooth step.
fn shared(dark: [f64; 4], light: [f64; 3], x: f64) -> [f64; 6] {
    let s = [dark[0], dark[1], 0.5 * (dark[2] + light[0]), light[1], light[2]].map(|at| smooth((x - at + dark[3]) / (2.0 * dark[3])));
    [1.0 - s[0], s[0] - s[1], s[1] - s[2], s[2] - s[3], s[3] - s[4], s[4]]
}
/// Wheels in the perceptual space (color-hdr-wheels): the zones share every tone between them, so that their weights are one together; exposure is stops, exact
/// where a zone has all of a tone; balance leaves the lightness of Oklab as it is and adds its colour in the hue plane; saturation is a share of the chroma, and
/// the hue stays. By the formula, for every zone and for all of them at once.
#[test]
fn perceptual_wheels_are_their_formula() {
    let pic = ramps();
    let names = ["hdr_black", "hdr_dark", "hdr_shadow", "hdr_light", "hdr_high", "hdr_spec"];
    let tint = |v: [f64; 4]| {
        let (r, a) = (v[0].hypot(v[1]), v[1].atan2(v[0]));
        let q = oklab([0, 1, 2].map(|c| (r * (a - c as f64 * std::f64::consts::TAU / 3.0).cos()).exp2()));
        [q[1] / q[0], q[2] / q[0]]
    };
    let grade = |c: C, zones: [[f64; 4]; 6], all: [f64; 4], dark: [f64; 4], light: [f64; 3]| -> C {
        let l = c.map(|v: f64| v.max(0.0).powf(2.4));
        let w = shared(dark, light, (luma(l).max(1e-7) / 0.18).log2());
        assert!((w.iter().sum::<f64>() - 1.0).abs() < 1e-12 && w.iter().all(|w| *w >= 0.0), "{w:?}");
        let mix = |f: &dyn Fn([f64; 4]) -> f64| (0..6).map(|z| w[z] * f(zones[z])).sum::<f64>();
        let q = oklab(l.map(|v| v * (mix(&|z| z[2]) + all[2]).exp2()));
        let (a, b) = (mix(&|z| tint(z)[0]) + tint(all)[0], mix(&|z| tint(z)[1]) + tint(all)[1]);
        let k = mix(&|z| z[3]) * all[3];
        from_oklab([q[0], (q[1] + q[0] * a) * k, (q[2] + q[0] * b) * k]).map(code)
    };
    let still = [0.0, 0.0, 0.0, 1.0];
    for (dark, light) in [([-4.0, -1.5, 1.0, 0.75], [-1.0, 1.5, 4.0]), ([-3.0, -1.5, 0.0, 0.5], [0.0, 1.0, 2.0]), ([-6.0, -4.0, -2.0, 1.5], [-2.0, -1.0, 0.5])] {
        let ranges = |m: &mut Value| {
            m["hdr_space"] = json!("perceptual");
            m["hdr_ranges"] = json!(dark);
            m["hdr_ranges2"] = json!([light[0], light[1], light[2], 0.0]);
        };
        for v in [[0.0, 0.0, 0.5, 1.0], [0.16, -0.09, 0.0, 1.0], [0.0, 0.0, 0.0, 1.5], [0.0, 0.0, 0.0, 0.0], [-0.08, 0.06, 0.3, 0.6]] {
            // (one by one, what falls behind a zone has room within the falloff)
            let v = [v[0], v[1], v[2] * (dark[3] / 0.75f64).min(1.0), v[3]];
            for z in 0..6 {
                let mut m = json!({names[z]: v});
                ranges(&mut m);
                let mut zones = [still; 6];
                zones[z] = v;
                held(&one(&m, &pic), &[&pic], 6e-3, &m.to_string(), |c| Some(grade(c[0], zones, still, dark, light)));
            }
            let mut m = json!({"hdr_global": v});
            ranges(&mut m);
            held(&one(&m, &pic), &[&pic], 6e-3, &m.to_string(), |c| Some(grade(c[0], [still; 6], v, dark, light)));
        }
        // the same on every zone is that on everything: their weights are one
        let v = [0.1, 0.05, 0.3, 1.2];
        let mut each = json!({});
        names.iter().for_each(|n| each[*n] = json!(v));
        ranges(&mut each);
        let mut all = json!({"hdr_global": v});
        ranges(&mut all);
        let (a, b) = (one(&each, &pic), one(&all, &pic));
        assert!(max_diff(&a, &b) < 4e-3, "{dark:?}: {}", max_diff(&a, &b));
        // rising exposures of all zones together
        let zones = [[0.0, 0.0, -0.2, 1.0], [0.0, 0.0, -0.1, 1.1], [0.05, 0.0, 0.0, 1.0], [0.0, 0.0, 0.1, 0.9], [-0.05, 0.02, 0.15, 1.0], [0.0, 0.0, 0.2, 1.0]];
        let mut m = json!({});
        (0..6).for_each(|z| m[names[z]] = json!(zones[z]));
        ranges(&mut m);
        held(&one(&m, &pic), &[&pic], 6e-3, "all zones", |c| Some(grade(c[0], zones, still, dark, light)));
    }
    // nothing set: the picture as it is, to the bit; and the other space is as it was
    assert_eq!(max_diff(&one(&json!({"hdr_space": "perceptual"}), &pic), &one(&json!({}), &pic)), 0.0);
}
/// color-hdr-wheels, "stops exact": where a zone has all of a tone its exposure is that many stops of the light, in the light space and in the perceptual one, to a
/// hundredth of a stop. (The formula of every pixel allows 6 thousandths of the code, which a thirtieth of the stops is.)
#[test]
fn stops_are_exact_where_a_zone_has_all_of_a_tone() {
    let names = ["hdr_black", "hdr_dark", "hdr_shadow", "hdr_light", "hdr_high"];
    // limits: -4, -1.5, the middle of 1 and -1, 1.5, 4, each a quarter of a stop wide to either side
    let tones = [-5.5f64, -2.75, -0.75, 0.75, 2.0];
    for space in ["perceptual"] {
        for (z, stop) in tones.into_iter().enumerate() {
            let c = code(0.18 * stop.exp2()) as f32;
            let pic = Pic::from_fn(64, 36, |_, _, _, _| [c, c, c, 1.0]);
            for e in [0.5f64, -0.5] {
                let mut m = json!({"hdr_space": space, "hdr_ranges": [-4.0, -1.5, 1.0, 0.25], "hdr_ranges2": [-1.0, 1.5, 4.0, 0.0]});
                m[names[z]] = json!([0.0, 0.0, e, 1.0]);
                // (as far as the falloff has room: half a stop is twice a quarter)
                let (got, was) = (one(&m, &pic).at(32, 18), one(&json!({}), &pic).at(32, 18));
                let stops = ((got[1].max(1e-9) as f64).powf(2.4) / (was[1].max(1e-9) as f64).powf(2.4)).log2();
                println!("{space} {} at {stop}: {stops:.4} for {e}", names[z]);
                assert!((stops - e).abs() < 0.01, "{space} {} at {stop}: {stops} stops for {e}", names[z]);
            }
        }
    }
}
/// The limits of the zones give them their tones: stops that are far apart do not turn tones around, and the weights are one at every tone for any limits, also
/// such that cross.
#[test]
fn shared_zones_are_one_at_every_tone() {
    let mut seed = 3u32;
    let mut random = move || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 8) as f32 / 16_777_216.0
    };
    for _ in 0..500 {
        let dark: [f32; 4] = [random() * 24.0 - 12.0, random() * 24.0 - 12.0, random() * 24.0 - 12.0, random() * 3.0];
        let light: [f32; 4] = [random() * 24.0 - 12.0, random() * 24.0 - 12.0, random() * 24.0 - 12.0, 0.0];
        let s = pn_render::zones::Shared::new(dark, light);
        for i in 0..=160 {
            let w = s.weights(-20.0 + i as f32 * 0.25);
            assert!((w.iter().sum::<f32>() - 1.0).abs() < 1e-5 && w.iter().all(|w| *w > -1e-6), "{dark:?} {light:?}: {w:?}");
        }
        let e: [f32; 6] = std::array::from_fn(|_| random() * 8.0 - 4.0);
        let t = s.bake(e, [[0.0; 3]; 6]);
        let tone = |i: usize| pn_render::zones::FIRST + pn_render::zones::SPAN * i as f32 / (pn_render::zones::N - 1) as f32 + t[i * 4];
        assert!((1..pn_render::zones::N).all(|i| tone(i) > tone(i - 1)), "{e:?}: tones are turned around");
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
/// color-qualifier-3d: the key by volume is its formula in each of its spaces: near a colour that is in it, softly, and not where one that was taken out is nearer.
/// Despill takes what lies in the direction of the key's colour out of the picture, as much as is said, and leaves everything else.
#[test]
fn a_volume_is_its_formula() {
    let pic = ramps();
    let (add, sub): (Vec<C>, Vec<C>) = (vec![[0.2, 0.7, 0.3], [0.3, 0.8, 0.35], [0.25, 0.6, 0.5]], vec![[0.45, 0.8, 0.3], [0.1, 0.5, 0.2]]);
    let axes = |space: usize, c: C| -> C {
        let y = luma(c);
        match space {
            1 => [0.5 * y, (c[2] - y) / 1.8556, (c[0] - y) / 1.5748],
            2 => {
                let q = oklab(c.map(|v| v.max(0.0).powf(2.2)));
                [0.5 * q[0], 2.5 * q[1], 2.5 * q[2]]
            }
            3 => {
                let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
                let d = mx - mn;
                let h = if d < 1e-9 { 0.0 } else if mx == c[0] { ((c[1] - c[2]) / d).rem_euclid(6.0) } else if mx == c[1] { (c[2] - c[0]) / d + 2.0 } else { (c[0] - c[1]) / d + 4.0 } / 6.0 * std::f64::consts::TAU;
                let s = if mx > 1e-9 { d / mx } else { 0.0 };
                [0.5 * s * h.cos(), 0.5 * s * h.sin(), 0.5 * mx]
            }
            _ => c,
        }
    };
    let strokes = || {
        let f = |v: &[C]| v.iter().map(|c| c.map(|x| x as f32)).collect::<Vec<_>>();
        vec![KeyStroke { sub: false, colors: f(&add[..2]) }, KeyStroke { sub: true, colors: f(&sub) }, KeyStroke { sub: false, colors: f(&add[2..]) }]
    };
    for (i, name) in ["rgb", "yuv", "lab", "hsl"].into_iter().enumerate() {
        for (size, soft) in [(0.05, 0.1), (0.2, 0.0), (0.0, 0.3)] {
            let mut id = 0;
            let g = of(|g| {
                id = g.node(json!({"qual_on": true, "qual_mode": "volume", "qual_space": name, "qual_size": size, "qual_soft": soft}));
                g.g.node_mut(id).unwrap().strokes = strokes();
            });
            let got = raw(&g, &pic, Some(id));
            let dist = |c: C, v: &[C]| v.iter().map(|p| (0..3).map(|k| (axes(i, *p)[k] - axes(i, c)[k]).powi(2)).sum::<f64>().sqrt()).fold(f64::MAX, f64::min);
            let sm = |a: f64, b: f64, x: f64| smooth((x - a) / (b - a));
            let key = |c: C| {
                let (da, ds) = (dist(c, &add), dist(c, &sub));
                let w = 0.5 * soft + 1e-4;
                ((1.0 - sm(size, size + soft + 1e-4, da)) * sm(-w, w, ds - da), da, ds)
            };
            let (mut seen, mut inside) = (0, 0);
            for (a, b) in pic.px.iter().zip(&got.px) {
                let (k, da, ds) = key(rgb(a));
                // (an edge that is hard is on either side of itself)
                if soft == 0.0 && ((da - size).abs() < 2e-3 || (ds - da).abs() < 2e-3) {
                    continue;
                }
                seen += 1;
                inside += (k > 0.5) as usize;
                assert!((b[0] as f64 - k).abs() < 0.02, "{name} {size} {soft}: {a:?} is {} of the key, not {k}", b[0]);
            }
            assert!(seen > 10000 && inside > 20, "{name} {size} {soft}: {seen} {inside}");
        }
    }
    // despill: on the whole picture (the key turned round is everything but a point)
    let amount = 0.8;
    let green = [0.1, 0.8, 0.2];
    let got = raw(
        &of(|g| {
            let n = g.node(json!({"qual_on": true, "qual_mode": "volume", "qual_size": 1.0, "qual_soft": 1.0, "qual_despill": 80}));
            g.g.node_mut(n).unwrap().strokes = vec![KeyStroke { sub: false, colors: vec![green.map(|v| v as f32)] }];
        }),
        &pic,
        None,
    );
    let d = green.map(|v| v - luma(green));
    let len = d.iter().map(|v| v * v).sum::<f64>().sqrt();
    let dir = d.map(|v| v / len);
    let (less, same) = (std::cell::Cell::new(0), std::cell::Cell::new(0));
    held(&got, &[&pic], 5e-3, "despill", |c| {
        // (the key reaches as far as that)
        let far = (0..3).map(|k| (c[0][k] - green[k]).powi(2)).sum::<f64>().sqrt();
        if far > 0.99 {
            return None;
        }
        let y = luma(c[0]);
        let m = (0..3).map(|k| (c[0][k] - y) * dir[k]).sum::<f64>().max(0.0);
        if m > 0.0 { less.set(less.get() + 1) } else { same.set(same.get() + 1) }
        Some([0, 1, 2].map(|k| c[0][k] - dir[k] * m * amount))
    });
    assert!(less.get() > 1000 && same.get() > 1000, "{} {}", less.get(), same.get());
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
