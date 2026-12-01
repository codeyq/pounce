//! Compiles a model Grade at a moment in time into GPU data: node uniforms, windows, baked curves, LUT textures and a register program.
pub(crate) use crate::graph::*;
use crate::luts::LutStore;
use crate::uniforms::*;
use crate::{Rendering, zones};
use pn_base::*;
use pn_color::*;
use pn_gpu::Tex;
use pn_model::schemas::{self, lp, np, tn, wp};
use pn_model::*;
use std::collections::HashMap;

pub mod fl {
    pub const BALANCE: u32 = 1;
    pub const LGG: u32 = 2;
    pub const OFFSET: u32 = 4;
    pub const LOG: u32 = 8;
    pub const HDR: u32 = 16;
    pub const CONTRAST: u32 = 32;
    pub const SAT: u32 = 64;
    pub const HUE: u32 = 128;
    pub const BOOST: u32 = 256;
    pub const RECOV: u32 = 512;
    pub const MIXER: u32 = 1024;
    pub const CURVE_Y: u32 = 2048;
    pub const CURVE_RGB: u32 = 4096;
    pub const HUECURVES: u32 = 8192;
    pub const LUT: u32 = 16384;
    pub const QUAL: u32 = 32768;
    pub const WIN: u32 = 65536;
    pub const SOFTCLIP: u32 = 131072;
    /// The node space is a log of its own: limits of tone are codes of `Transfer::tone_code`.
    pub const TONE: u32 = 16777216;
    /// Of `LGG`: a gamma that is not 1 (three powers of every pixel).
    pub const GAMMA: u32 = 33554432;
    pub const LUMMIX: u32 = 262144;
    pub const KEYIN: u32 = 524288;
    pub const EXTQ: u32 = 1048576;
    pub const EXTK: u32 = 2097152;
    pub const RAWQ: u32 = 4194304;
}
pub const CURVE_N: usize = 1024;
pub const HCURVE_N: usize = 512;
pub const MAX_LUTS: usize = 8;

/// Neighbourhood work a node needs besides the pixel program. Lengths are timeline pixels.
#[derive(Clone, Debug, PartialEq)]
pub struct Spatial {
    pub node: Id,
    pub blur: f32,
    /// Shares of red, green and blue.
    pub blur_rgb: [f32; 3],
    pub sharpen: f32,
    pub sharpen_radius: f32,
    /// Per cent of the code range.
    pub sharpen_coring: f32,
    pub sharpen_rgb: [f32; 3],
    pub mist: f32,
    pub mist_rgb: [f32; 3],
    pub nr_luma: f32,
    pub nr_chroma: f32,
    pub nr_radius: i32,
    /// 0 faster, 1 better, 2 enhanced.
    pub nr_mode: i32,
    pub nr_blend: f32,
    pub mid_detail: f32,
    pub key_blur: f32,
    pub nr_frames: i32,
    pub nr_t_luma: f32,
    pub nr_t_chroma: f32,
    pub nr_motion: f32,
}
impl Spatial {
    pub fn temporal(&self) -> bool {
        self.nr_frames > 0 && (self.nr_t_luma > 0.0 || self.nr_t_chroma > 0.0)
    }
    pub fn spatial_nr(&self) -> bool {
        (self.nr_luma > 0.0 || self.nr_chroma > 0.0) && self.nr_blend > 0.0
    }
    pub fn denoise(&self) -> bool {
        self.spatial_nr() || self.temporal()
    }
    pub fn detail(&self) -> bool {
        let some = |v: f32, rgb: [f32; 3]| v > 0.0 && rgb != [0.0; 3];
        some(self.blur, self.blur_rgb) || some(self.sharpen, self.sharpen_rgb) || some(self.mist, self.mist_rgb) || self.mid_detail != 0.0
    }
    pub fn any(&self) -> bool {
        self.denoise() || self.detail()
    }
}
/// Project-level inputs of grade compilation.
#[derive(Copy, Clone, Debug)]
pub struct Env {
    pub space: ColorSpace,
    pub aspect: f32,
    pub shown: Rendering,
    /// The result is the key of this node as grey.
    pub key: Option<Id>,
}
#[derive(Clone, Default)]
pub struct Compiled {
    pub nodes: Vec<NodeU>,
    pub wins: Vec<WinU>,
    pub pts: Vec<[f32; 2]>,
    pub curves: Vec<f32>,
    pub ops: Vec<[u32; 4]>,
    pub luts: Vec<Tex>,
    /// How much of curves, windows, points and LUTs there was when a node was added: all that it reads lies before.
    pub(crate) marks: Vec<[usize; 4]>,
    /// Masks that windows read, and their pictures once made (same order).
    pub(crate) matte_files: Vec<crate::mattes::Request>,
    pub(crate) mattes: Vec<Tex>,
    /// Structure hash for the shader JIT (feature flags + wiring, not values).
    pub sig: u64,
    pub spatial: Vec<Spatial>,
    /// The graph needs several passes: `ops`/`sig` are empty and the renderer schedules this instead.
    pub(crate) graph: Option<Graph>,
    /// The output node provides layer alpha (keyer as last node).
    pub(crate) alpha: bool,
    pub(crate) warnings: Vec<String>,
}
impl Compiled {
    fn put(&mut self, u: NodeU) {
        self.nodes.push(u);
        self.marks.push([self.curves.len(), self.wins.len(), self.pts.len(), self.luts.len()])
    }
}
impl Compiled {
    pub fn is_identity(&self) -> bool {
        self.ops.is_empty() && self.graph.is_none()
    }
    pub(crate) fn ext(&self) -> bool {
        self.ops.iter().any(|o| o[0] & 255 >= 4) || !self.matte_files.is_empty()
    }
}

/// White balance + exposure matrix in linear RGB of `g`. temp: + = warmer, tint: + = magenta.
pub fn balance_matrix(g: Gamut, exposure: f32, temp: f32, tint: f32) -> Mat3 {
    let k = 2f64.powf(exposure as f64);
    if temp == 0.0 && tint == 0.0 {
        return Mat3::diag(k, k, k);
    }
    // move the white along the daylight locus in mired (100 units = 75 mired) and across it for tint
    let mired = 1e6 / 6504.0;
    let w0 = cct_xy(1e6 / mired);
    let w1 = cct_xy(1e6 / (mired + temp as f64 * 0.75).clamp(40.0, 600.0));
    let d = (w1.0 + tint as f64 * 0.00012, w1.1 - tint as f64 * 0.00030);
    let w = (g.white().0 + d.0 - w0.0, g.white().1 + d.1 - w0.1);
    let m = g.to_xyz().inverse().mul(&bradford(g.white(), w)).mul(&g.to_xyz());
    // keep luminance of neutral
    let y: f64 = {
        let o = m.apply([1.0; 3]);
        let l = g.luma();
        o[0] * l[0] + o[1] * l[1] + o[2] * l[2]
    };
    let s = k / y.max(1e-6);
    Mat3(m.0.map(|x| x * s))
}
fn m4(m: &Mat3) -> [[f32; 4]; 4] {
    let c = m.msl();
    [c[0], c[1], c[2], [0.0, 0.0, 0.0, 1.0]]
}
/// Color balance puck (x, y) -> per-channel offsets that sum to ~0 (hue direction as on a vectorscope-style wheel: red at 0.. see UI).
pub fn wheel_to_rgb(x: f32, y: f32) -> [f32; 3] {
    let (r, a) = ((x * x + y * y).sqrt(), y.atan2(x));
    std::array::from_fn(|c| r * (a - c as f32 * 2.094_395_1).cos() * 0.5)
}
fn neutral_vec(v: [f32; 4], d: [f32; 4]) -> bool {
    v == d
}

pub fn topo(g: &Grade) -> Vec<&Node> {
    fn visit<'a>(g: &'a Grade, id: Id, seen: &mut Vec<Id>, out: &mut Vec<&'a Node>, depth: usize) {
        if id == 0 || seen.contains(&id) || depth > 256 {
            return;
        }
        seen.push(id);
        if let Some(n) = g.node(id) {
            for i in n.inputs.iter().chain(std::iter::once(&n.key_in)) {
                visit(g, *i, seen, out, depth + 1)
            }
            out.push(n)
        }
    }
    let (mut seen, mut out) = (vec![], vec![]);
    visit(g, g.output, &mut seen, &mut out, 0);
    out
}
/// `t` is clip-local content time. `space` is the node space. `aspect` = frame width / height.
pub fn compile(g: &Grade, t: Time, space: ColorSpace, aspect: f32, store: &LutStore) -> Compiled {
    compile_env(g, t, &Env { space, aspect, shown: Rendering::default(), key: None }, store)
}
/// Cheap test: can this grade contain neighbourhood work at all?
pub(crate) fn may_be_staged(g: &Grade, t: Time) -> bool {
    let s = schemas::node();
    g.nodes.iter().any(|n| {
        n.enabled
            && match n.kind {
                NodeType::Fx => true,
                NodeType::Corrector => {
                    spatial(n, t).any() || n.params.f(s, np::KEY_BLUR, t) > 0.0 || crate::fx::spatial::Finesse::of(n, t).spatial()
                }
                _ => false,
            }
    })
}
fn effect_of(n: &Node) -> Effect {
    Effect { params: n.params.clone(), ..Effect::new(n.id, &n.fx) }
}
/// The frames on each side that the noise reduction of a node looks at: `Spatial::temporal` of it without the rest, for the plan of every frame.
fn looks_around(n: &Node, t: Time) -> i32 {
    let (s, p) = (schemas::node(), &n.params);
    if p.f(s, np::NR_T_LUMA, t) <= 0.0 && p.f(s, np::NR_T_CHROMA, t) <= 0.0 { 0 } else { p.i(s, np::NR_FRAMES, t).clamp(0, 3) }
}
/// Largest number of neighbour frames (each side) any active node asks for.
pub(crate) fn temporal_frames(g: &Grade, t: Time) -> i32 {
    let of = |n: &&Node| match n.kind {
        NodeType::Corrector => Some(looks_around(n, t)),
        NodeType::Fx => Some(crate::fx::reach(&effect_of(n), t)),
        _ => None,
    };
    topo(g).iter().filter(|n| n.enabled).filter_map(of).max().unwrap_or(0)
}
pub fn compile_env(g: &Grade, t: Time, env: &Env, store: &LutStore) -> Compiled {
    let mut o = Compiled::default();
    let mut vals = vec![Val::Source];
    let mut map: HashMap<Id, Vid> = HashMap::from([(0, SOURCE)]);
    let order = topo(g);
    let channels = splitter_channels(g, &order);
    let (space, aspect) = (env.space, env.aspect);
    for n in &order {
        let n: &Node = n;
        let ch = channels.get(&n.id).copied();
        let src = |k: usize, vals: &mut Vec<Val>| -> Vid {
            let id = *n.inputs.get(k).unwrap_or(&0);
            let v = *map.get(&id).unwrap_or(&SOURCE);
            // one output of a channel splitter is a monochrome picture of that channel
            if let (Some(c), true) = (ch, g.node(id).is_some_and(|m| m.kind == NodeType::Splitter && m.enabled)) {
                vals.push(Val::Op(PixOp { ty: 7, node: 0, src: vec![v], key: None, n: 1, blend: 0, w: c }));
                return vals.len() - 1;
            }
            v
        };
        let push = |vals: &mut Vec<Val>, v: Val| -> Vid {
            vals.push(v);
            vals.len() - 1
        };
        // a node that does nothing is its input; whoever asks for its key gets that of a node without one
        let key_read = g.nodes.iter().any(|m| m.key_in == n.id || (m.kind == NodeType::Layer && m.inputs.contains(&n.id)));
        let passed = |v: Vid, vals: &mut Vec<Val>, o: &mut Compiled| -> Vid {
            if !key_read || v == SOURCE {
                return v;
            }
            let node = o.nodes.len() as u32;
            o.put(NodeU::default_());
            vals.push(Val::Op(PixOp { ty: 0, node, src: vec![v], key: None, n: 1, blend: 0, w: 0 }));
            vals.len() - 1
        };
        if !n.enabled {
            let r = src(0, &mut vals);
            let r = passed(r, &mut vals, &mut o);
            map.insert(n.id, r);
            continue;
        }
        let key = (n.key_in != 0).then(|| *map.get(&n.key_in).unwrap_or(&SOURCE));
        let out = match n.kind {
            NodeType::Corrector => {
                let a = src(0, &mut vals);
                let (mut u, mut f) = corrector(n, t, space, aspect, store, &mut o);
                if n.params.f(schemas::node(), np::MIX, t) <= 0.0 {
                    let r = passed(a, &mut vals, &mut o);
                    map.insert(n.id, r);
                    continue;
                }
                if key.is_some() {
                    f |= fl::KEYIN
                }
                let sp = spatial(n, t);
                if sp.any() || sp.key_blur > 0.0 {
                    o.spatial.push(sp.clone())
                }
                // (a key that is handed on is one too: it may be inverted, or made of two)
                let key_out = f & (fl::QUAL | fl::WIN | fl::KEYIN) != 0;
                if f & !(fl::QUAL | fl::WIN | fl::KEYIN) == 0 && !sp.any() && !(key_out && key_read) && env.key != Some(n.id) {
                    let r = passed(a, &mut vals, &mut o);
                    map.insert(n.id, r);
                    continue;
                }
                u.win[3] = f;
                let node = o.nodes.len() as u32;
                let fine = crate::fx::spatial::Finesse::of(n, t);
                let fix_qual = f & fl::QUAL != 0 && fine.spatial();
                let fix_key = sp.key_blur > 0.0 && f & (fl::QUAL | fl::WIN | fl::KEYIN) != 0;
                o.put(u);
                if !sp.any() && !fix_qual && !fix_key {
                    push(&mut vals, Val::Op(PixOp { ty: 0, node, src: vec![a], key, n: 1, blend: 0, w: f }))
                } else {
                    // input -> noise reduction -> detail -> corrector; the key looks at the denoised input and everything is mixed over the untouched input
                    let d = if sp.denoise() { push(&mut vals, Val::Work(Work::Denoise(sp.clone()), a)) } else { a };
                    let p = if sp.detail() { push(&mut vals, Val::Work(Work::Detail(sp.clone()), d)) } else { d };
                    let (mut ext, mut fl_) = (a, f);
                    if fix_qual {
                        let raw = push(
                            &mut vals,
                            Val::Op(PixOp { ty: 8, node, src: vec![a, a, d, a], key: None, n: 1, blend: 0, w: fl::QUAL | fl::RAWQ }),
                        );
                        ext = push(&mut vals, Val::Work(Work::Matte(fine), raw));
                        fl_ |= fl::EXTQ;
                    }
                    if fix_key {
                        let k = push(
                            &mut vals,
                            Val::Op(PixOp {
                                ty: 8,
                                node,
                                src: vec![a, a, d, ext],
                                key,
                                n: 1,
                                blend: 0,
                                w: fl_ & (fl::QUAL | fl::WIN | fl::KEYIN | fl::EXTQ),
                            }),
                        );
                        ext = push(&mut vals, Val::Work(Work::KeyBlur(sp.key_blur), k));
                        fl_ = (fl_ & !fl::EXTQ) | fl::EXTK;
                    }
                    push(&mut vals, Val::Op(PixOp { ty: 5, node, src: vec![p, a, d, ext], key, n: 1, blend: 0, w: fl_ }))
                }
            }
            NodeType::Parallel | NodeType::Layer => {
                let ins: Vec<Vid> = (0..n.inputs.len().max(1)).map(|k| src(k, &mut vals)).collect();
                let s = schemas::layer();
                let mut u = NodeU::default_();
                u.key[3] = n.params.f(s, lp::OPACITY, t);
                let bl = n.params.i(s, lp::BLEND, t) as u32;
                let node = o.nodes.len() as u32;
                o.put(u);
                if n.kind == NodeType::Parallel {
                    if ins.len() <= 4 {
                        push(&mut vals, Val::Op(PixOp { ty: 1, node, n: ins.len() as u32, src: ins, key: None, blend: bl, w: 0 }))
                    } else {
                        let mut acc =
                            push(&mut vals, Val::Op(PixOp { ty: 9, node, n: 4, src: ins[..4].to_vec(), key: None, blend: 0, w: 0 }));
                        for c in ins[4..].chunks(3) {
                            let mut v = vec![acc];
                            v.extend_from_slice(c);
                            acc = push(&mut vals, Val::Op(PixOp { ty: 9, node, n: v.len() as u32, src: v, key: None, blend: 0, w: 0 }))
                        }
                        push(
                            &mut vals,
                            Val::Op(PixOp { ty: 10, node, n: 2, src: vec![ins[0], acc], key: None, blend: 0, w: ins.len() as u32 }),
                        )
                    }
                } else {
                    let mut acc = ins[0];
                    if ins.len() == 1 {
                        acc = push(&mut vals, Val::Op(PixOp { ty: 2, node, n: 1, src: vec![acc], key: None, blend: bl, w: 0 }))
                    }
                    for c in ins[1..].chunks(3) {
                        let mut v = vec![acc];
                        v.extend_from_slice(c);
                        acc = push(&mut vals, Val::Op(PixOp { ty: 2, node, n: v.len() as u32, src: v, key: None, blend: bl, w: 0 }))
                    }
                    acc
                }
            }
            NodeType::Combiner => {
                let ins: Vec<Vid> = (0..3)
                    .map(|i| {
                        let k = i.min(n.inputs.len().saturating_sub(1));
                        let id = *n.inputs.get(k).unwrap_or(&0);
                        *map.get(&id).unwrap_or(&SOURCE)
                    })
                    .collect();
                let node = o.nodes.len() as u32;
                o.put(NodeU::default_());
                push(&mut vals, Val::Op(PixOp { ty: 3, node, src: ins, key: None, n: 3, blend: 0, w: 0 }))
            }
            NodeType::Splitter => {
                let v = *map.get(n.inputs.first().unwrap_or(&0)).unwrap_or(&SOURCE);
                passed(v, &mut vals, &mut o)
            }
            NodeType::Transform => {
                let mut v = src(0, &mut vals);
                if let Some(x) = transform_node(n, t, env, &mut o.warnings) {
                    let node = o.nodes.len() as u32;
                    o.put(x.into());
                    v = push(&mut vals, Val::Op(PixOp { ty: 4, node, src: vec![v], key: None, n: 1, blend: 0, w: 0 }));
                }
                if !n.lut.is_empty() {
                    let (u, f) = corrector(n, t, space, aspect, store, &mut o);
                    if f & fl::LUT != 0 {
                        let node = o.nodes.len() as u32;
                        o.put(u);
                        v = push(&mut vals, Val::Op(PixOp { ty: 0, node, src: vec![v], key: None, n: 1, blend: 0, w: fl::LUT }))
                    }
                }
                v
            }
            NodeType::Fx => {
                let a = src(0, &mut vals);
                let Some(sc) = schemas::video_fx(&n.fx) else {
                    if !n.fx.is_empty() {
                        o.warnings.push(format!("unknown effect '{}'", n.fx))
                    }
                    let a = passed(a, &mut vals, &mut o);
                    map.insert(n.id, a);
                    continue;
                };
                // it decides how much of the picture there is
                let covers = sc.flags & schemas::fx_flags::ALPHA != 0 && n.id == g.output;
                o.alpha |= covers;
                let fx = push(&mut vals, Val::Work(Work::Fx(effect_of(n)), a));
                // windows and a connected key limit the effect
                let mut u = NodeU::default_();
                let mut f = windows(n, t, aspect, &mut u, &mut o);
                if key.is_some() {
                    f |= fl::KEYIN
                }
                if f == 0 {
                    fx
                } else {
                    let node = o.nodes.len() as u32;
                    o.put(u);
                    push(&mut vals, Val::Op(PixOp { ty: 5, node, src: vec![fx, a, a, a], key, n: 1, blend: covers as u32, w: f }))
                }
            }
        };
        map.insert(n.id, out);
    }
    let mut out = *map.get(&g.output).unwrap_or(&SOURCE);
    if let Some(v) = env.key.and_then(|k| map.get(&k).copied()) {
        // the key of a node travels in its alpha
        vals.push(Val::Op(PixOp { ty: 7, node: 0, src: vec![v], key: None, n: 1, blend: 0, w: 3 }));
        out = vals.len() - 1;
    }
    let gr = Graph { vals, out };
    if gr.out == SOURCE {
        o.nodes.clear();
        return o;
    }
    if gr.has_work() {
        o.graph = Some(gr);
        return o;
    }
    match gr.schedule(&[gr.out], true, false) {
        Some(mut st) if st.len() == 1 => {
            let s = st.pop().unwrap();
            o.sig = s.sig();
            o.ops = s.ops
        }
        // too much for one program: several passes
        _ => o.graph = Some(gr),
    }
    o
}
/// For every node fed by a splitter: the colour channel its chain delivers to a combiner (0 red, 1 green, 2 blue). Ambiguous chains see full RGB.
fn splitter_channels(g: &Grade, order: &[&Node]) -> HashMap<Id, u32> {
    let mut out = HashMap::new();
    if !order.iter().any(|n| n.kind == NodeType::Splitter) {
        return out;
    }
    fn walk(order: &[&Node], id: Id, depth: usize, found: &mut Vec<u32>) {
        if depth > 64 {
            return;
        }
        for m in order {
            for (k, i) in m.inputs.iter().enumerate() {
                if *i == id {
                    if m.kind == NodeType::Combiner { found.push(k.min(2) as u32) } else { walk(order, m.id, depth + 1, found) }
                }
            }
        }
    }
    for n in order {
        if n.kind == NodeType::Combiner || !n.inputs.iter().any(|i| g.node(*i).is_some_and(|m| m.kind == NodeType::Splitter)) {
            continue;
        }
        let mut f = vec![];
        walk(order, n.id, 0, &mut f);
        f.sort();
        f.dedup();
        if f.len() == 1 {
            out.insert(n.id, f[0]);
        }
    }
    out
}
fn transform_node(n: &Node, t: Time, env: &Env, warnings: &mut Vec<String>) -> Option<XformU> {
    let s = schemas::transform_node();
    let a = named_space(n.params.str(s, tn::IN_SPACE), env.space, warnings);
    let b = named_space(n.params.str(s, tn::OUT_SPACE), env.space, warnings);
    xform(a, b, n.params.i(s, tn::TONE_MAP, t), n.params.b(s, tn::GAMUT_MAP, t), env.shown)
}
/// Registry space, "" = `own`.
pub(crate) fn named_space(id: &str, own: ColorSpace, warnings: &mut Vec<String>) -> ColorSpace {
    if id.is_empty() {
        return own;
    }
    find_space(id).map(|d| d.space).unwrap_or_else(|| {
        warnings.push(format!("unknown color space '{id}'"));
        own
    })
}
/// Conversion between spaces with tone mapping (0 none, 1 rendering, 2 inverse rendering) and gamut compression. None: identity.
pub(crate) fn xform(a: ColorSpace, b: ColorSpace, mode: i32, gamut: bool, r: Rendering) -> Option<XformU> {
    if a == b && mode == 0 && !gamut {
        return None;
    }
    let r = Rendering { drt: if r.drt == Drt::None { Drt::Pounce } else { r.drt }, ..r };
    let plain = xform_to(a, b, r);
    let params = match mode {
        1 => r.params(a.gamut, b),
        2 => r.params(b.gamut, a),
        _ => return Some(XformU { mode: [0.0, gamut as u8 as f32, 0.0, 0.0], ..plain }),
    };
    Some(XformU {
        from_display: params.to_display.inverse().msl(),
        drt: DrtU::new(&params),
        mode: [mode as f32, gamut as u8 as f32, 0.0, 0.0],
        ..plain
    })
}
/// The plain conversion.
pub(crate) fn xform_to(a: ColorSpace, b: ColorSpace, r: Rendering) -> XformU {
    let params = Rendering { drt: Drt::None, ..r }.params(a.gamut, b);
    XformU {
        m: a.gamut.to(b.gamut).msl(),
        from_display: params.to_display.inverse().msl(),
        in_tf: a.tf.into(),
        out_tf: b.tf.into(),
        drt: DrtU::new(&params),
        mode: [0.0; 4],
        // gamut compression is the rendering's own, towards the target gamut
        rgc: DrtU::new(&r.params(b.gamut, b)).rgc,
    }
}
pub fn spatial(n: &Node, t: Time) -> Spatial {
    let s = schemas::node();
    let f = |i| n.params.f(s, i, t);
    let rgb = |i| {
        let v = n.params.get(s, i, t);
        [v[0], v[1], v[2]]
    };
    Spatial {
        node: n.id,
        blur: f(np::BLUR),
        blur_rgb: rgb(np::BLUR_RGB),
        sharpen: f(np::SHARPEN),
        sharpen_radius: f(np::SHARPEN_RADIUS),
        sharpen_coring: f(np::SHARPEN_CORING),
        sharpen_rgb: rgb(np::SHARPEN_RGB),
        mist: f(np::MIST),
        mist_rgb: rgb(np::MIST_RGB),
        nr_luma: f(np::NR_LUMA),
        nr_chroma: f(np::NR_CHROMA),
        nr_radius: n.params.i(s, np::NR_RADIUS, t),
        nr_mode: n.params.i(s, np::NR_MODE, t),
        nr_blend: f(np::NR_BLEND),
        mid_detail: f(np::MID_DETAIL),
        key_blur: f(np::KEY_BLUR),
        nr_frames: n.params.i(s, np::NR_FRAMES, t),
        nr_t_luma: f(np::NR_T_LUMA),
        nr_t_chroma: f(np::NR_T_CHROMA),
        nr_motion: f(np::NR_MOTION),
    }
}
impl NodeU {
    pub fn default_() -> NodeU {
        let mut u: NodeU = bytemuck::Zeroable::zeroed();
        u.bal = m4(&Mat3::ID);
        u.mixer = m4(&Mat3::ID);
        u.inv_gamma = [1.0; 4];
        u.gain = [1.0; 4];
        u.hdr_global = [0., 0., 0., 1.];
        u.tone = [1., 0., 1., 0.];
        u.hue_rot = [1., 0., 0., 0.];
        u.key = [1., 0., 0., 1.];
        u.curve_a = [-1; 4];
        u.curve_b = [-1; 4];
        u.curve_c = [-1; 4];
        u
    }
}
fn corrector(n: &Node, t: Time, space: ColorSpace, aspect: f32, store: &LutStore, o: &mut Compiled) -> (NodeU, u32) {
    let s = schemas::node();
    let mut u = NodeU::default_();
    let mut f = 0u32;
    if n.kind == NodeType::Corrector {
        let g = |i: usize| n.params.get(s, i, t);
        let v = |i: usize| n.params.f(s, i, t);
        let (ex, tp, ti) = (v(np::EXPOSURE), v(np::TEMP), v(np::TINT));
        if ex != 0.0 || tp != 0.0 || ti != 0.0 {
            f |= fl::BALANCE;
            u.bal = m4(&balance_matrix(space.gamut, ex, tp, ti))
        }
        let (li, ga, gn, of) = (g(np::LIFT), g(np::GAMMA), g(np::GAIN), g(np::OFFSET));
        if !neutral_vec(li, [0.0; 4]) || !neutral_vec(ga, [1.0; 4]) || !neutral_vec(gn, [1.0; 4]) {
            f |= fl::LGG;
            for c in 0..3 {
                u.lift[c] = li[c] + li[3];
                u.inv_gamma[c] = 1.0 / (ga[c] * ga[3]).max(0.02);
                u.gain[c] = gn[c] * gn[3]
            }
            if u.inv_gamma[..3] != [1.0; 3] {
                f |= fl::GAMMA
            }
        }
        if !neutral_vec(of, [0.0; 4]) {
            f |= fl::OFFSET;
            for c in 0..3 {
                u.offset[c] = of[c] + of[3]
            }
        }
        let (a, b, c) = (g(np::LOG_SHADOW), g(np::LOG_MID), g(np::LOG_HIGH));
        if a != [0.0; 4] || b != [0.0; 4] || c != [0.0; 4] {
            f |= fl::LOG;
            for k in 0..3 {
                u.log_sh[k] = a[k] + a[3];
                u.log_mid[k] = b[k] + b[3];
                u.log_hi[k] = c[k] + c[3]
            }
            let (lo, hi) = (v(np::LOG_LOW_RANGE), v(np::LOG_HIGH_RANGE));
            let zones = [u.log_sh, u.log_mid, u.log_hi].map(|z| [z[0], z[1], z[2]]);
            // the offsets are codes, the steps between them lie on the scale of tones: how far a step may fall goes by the steepest place of the two
            let steep = zones::steepest(space.tf);
            u.log_range = [lo, hi, zones::log_softness(zones.map(|z| z.map(|v| v * steep)), lo, hi, 0.14), 0.0];
        }
        // zones and recovery are one curve: together, too, they must not turn tones around
        let wheel = |z: [f32; 4]| wheel_to_rgb(z[0], z[1]).map(|w| w * 2.0 + z[2]);
        let (r1, r2) = (g(np::HDR_RANGES), g(np::HDR_RANGES2));
        let mut tone = zones::Zones::default();
        for (i, z) in [np::HDR_BLACK, np::HDR_DARK, np::HDR_SHADOW, np::HDR_LIGHT, np::HDR_HIGH, np::HDR_SPEC].into_iter().enumerate() {
            let z = g(z);
            tone.add(if i < 3 { r1[i] } else { r2[i - 3] }, r1[3].max(0.05), i >= 3, wheel(z), z[3].max(0.0));
        }
        let (rs, rh) = (v(np::SHADOWS) / 100.0 * 2.0, v(np::HIGHLIGHTS) / 100.0 * 2.0);
        let mut zone_table = -1;
        if !tone.is_empty() {
            f |= fl::HDR;
            tone.add(2.25, 1.95, true, [rh; 3], 1.0);
            tone.add(-2.4, 2.1, false, [rs; 3], 1.0);
            zone_table = o.curves.len() as i32;
            o.curves.extend(tone.bake());
        } else if rs != 0.0 || rh != 0.0 {
            f |= fl::RECOV
        }
        let z = g(np::HDR_GLOBAL);
        if z != [0.0, 0.0, 0.0, 1.0] {
            f |= fl::HDR;
            let w = wheel(z);
            u.hdr_global = [w[0], w[1], w[2], z[3].max(0.0)]
        }
        let (ct, pv, sa, bo) = (v(np::CONTRAST), v(np::PIVOT), v(np::SAT), v(np::COLOR_BOOST) / 100.0);
        if ct != 1.0 {
            f |= fl::CONTRAST
        }
        if sa != 1.0 {
            f |= fl::SAT
        }
        if bo != 0.0 {
            f |= fl::BOOST
        }
        u.tone = [ct, if pv > 0.0 { pv } else { pivot_auto(space) }, sa, bo];
        let hue = v(np::HUE).to_radians();
        if hue != 0.0 {
            f |= fl::HUE
        }
        let (lm, sl, sh) = (v(np::LUM_MIX) / 100.0, v(np::SOFT_LOW) / 100.0, v(np::SOFT_HIGH) / 100.0);
        if lm != 0.0 {
            f |= fl::LUMMIX
        }
        if sl > 0.0 || sh > 0.0 {
            f |= fl::SOFTCLIP
        }
        if f & (fl::LOG | fl::SOFTCLIP) != 0 && space.tf.other_log() {
            f |= fl::TONE
        }
        u.hue_rot = [hue.cos(), hue.sin(), lm, sl];
        let mono = n.params.b(s, np::MIX_MONO, t);
        u.recov = [rs, rh, sh, mono as u8 as f32];
        let (mr, mg, mb) = (g(np::MIX_R), g(np::MIX_G), g(np::MIX_B));
        let mut m = Mat3([mr[0], mr[1], mr[2], mg[0], mg[1], mg[2], mb[0], mb[1], mb[2]].map(|x| x as f64));
        let keep = n.params.b(s, np::MIX_PRESERVE, t);
        // in black and white the weights are what the luminance is made of: as many of them as make one keep it (a grey stays the grey that it is)
        let sum = m.0[0] + m.0[1] + m.0[2];
        if mono && keep && sum.abs() > 1e-3 {
            m.0[..3].iter_mut().for_each(|x| *x /= sum);
        }
        if m != Mat3::ID || mono {
            f |= fl::MIXER;
            u.mixer = m4(&m)
        }
        u.lut_info[2] = (keep && !mono) as u8 as f32;
        // curves
        let share = g(np::CURVE_MIX).map(|x| (x / 100.0).clamp(0.0, 1.0));
        let mut put = |pts: &Curve, hue: bool, periodic: bool, share: f32| -> i32 {
            if pts.is_empty() || share <= 0.0 {
                return -1;
            }
            if !hue && pts.iter().all(|p| (p[0] - p[1]).abs() < 1e-6) {
                return -1;
            }
            if hue && pts.iter().all(|p| (p[1] - 0.5).abs() < 1e-6) {
                return -1;
            }
            let off = o.curves.len() as i32;
            let mut v = if hue { bake_curve(pts, HCURVE_N, periodic, Some(0.5)) } else { bake_curve(pts, CURVE_N, false, None) };
            // a share of the curve: that far from the straight line towards it
            if share < 1.0 {
                let top = (v.len() - 1) as f32;
                v.iter_mut().enumerate().for_each(|(i, y)| *y = i as f32 / top + (*y - i as f32 / top) * share);
            }
            o.curves.extend(v);
            off
        };
        let cv = &n.curves;
        u.curve_a = [put(&cv.y, false, false, share[0]), put(&cv.r, false, false, share[1]), put(&cv.g, false, false, share[2]), put(&cv.b, false, false, share[3])];
        u.curve_b =
            [put(&cv.hue_hue, true, true, 1.0), put(&cv.hue_sat, true, true, 1.0), put(&cv.hue_lum, true, true, 1.0), put(&cv.lum_sat, true, false, 1.0)];
        u.curve_c = [put(&cv.sat_sat, true, false, 1.0), put(&cv.sat_lum, true, false, 1.0), zone_table, n.params.i(s, np::KEY_COMBINE, t)];
        if u.curve_a[0] >= 0 {
            f |= fl::CURVE_Y
        }
        if u.curve_a[1..].iter().any(|x| *x >= 0) {
            f |= fl::CURVE_RGB
        }
        if u.curve_b.iter().chain(&u.curve_c[..2]).any(|x| *x >= 0) {
            f |= fl::HUECURVES
        }
        if n.params.b(s, np::QUAL_ON, t) {
            f |= fl::QUAL;
            u.qual = [g(np::QUAL_HUE), g(np::QUAL_SAT), g(np::QUAL_LUM), g(np::QUAL_R), g(np::QUAL_G), g(np::QUAL_B), g(np::QUAL_CLEAN)];
            u.lut_info[3] = n.params.i(s, np::QUAL_MODE, t) as f32;
            u.win[2] = n.params.b(s, np::QUAL_INVERT, t) as u32;
        }
        u.key = [v(np::KEY_GAIN), v(np::KEY_OFFSET), n.params.b(s, np::KEY_INVERT, t) as u8 as f32, v(np::MIX)];
        f |= windows(n, t, aspect, &mut u, o);
    }
    if !n.lut.is_empty() && n.lut_mix > 0.0 {
        match store.texture(&n.lut).and_then(|t| lut_slot(&mut o.luts, t)) {
            Ok(slot) => {
                f |= fl::LUT;
                u.lut_info[0] = slot as f32;
                u.lut_info[1] = n.lut_mix.clamp(0.0, 1.0);
            }
            Err(e) => o.warnings.push(format!("LUT {}: {e:#}", n.lut)),
        }
    }
    if u.key[3] <= 0.0 {
        f = 0
    }
    (u, f)
}
/// Nodes with the same LUT share a slot.
fn lut_slot(luts: &mut Vec<Tex>, t: Tex) -> Result<usize> {
    if let Some(i) = luts.iter().position(|x| x.ptr_eq(&t)) {
        return Ok(i);
    }
    ensure!(luts.len() < MAX_LUTS, "not applied, a node graph can use {MAX_LUTS} different LUTs");
    luts.push(t);
    Ok(luts.len() - 1)
}
fn windows(n: &Node, t: Time, aspect: f32, u: &mut NodeU, o: &mut Compiled) -> u32 {
    let first = o.wins.len() as u32;
    for w in n.windows.iter().filter(|w| !w.disabled) {
        if w.kind == WindowType::Matte {
            matte(w, t, aspect, o)
        } else if let Some(x) = window(w, t, aspect, &mut o.pts) {
            o.wins.push(x)
        }
    }
    let cnt = o.wins.len() as u32 - first;
    if cnt == 0 {
        return 0;
    }
    (u.win[0], u.win[1]) = (first, cnt);
    fl::WIN
}
pub fn pivot_auto(s: ColorSpace) -> f32 {
    s.mid_grey() as f32
}
/// A window that reads a mask; its picture is made before the program runs (`Renderer::mattes`).
fn matte(w: &Window, t: Time, aspect: f32, o: &mut Compiled) {
    let (s, p) = (schemas::window(), &w.params);
    let mut u: WinU = bytemuck::Zeroable::zeroed();
    u.a = [5, w.op as u32, w.invert as u32, 0];
    u.r = [1.0, 0.0, p.f(s, wp::OPACITY, t), aspect];
    u.b[1] = o.matte_files.len() as u32;
    if o.matte_files.len() >= crate::mattes::MAX {
        o.warnings.push(format!("a grade can read {} masks; the others cover nothing", crate::mattes::MAX));
        (u.b[1], u.r[2]) = (0, 0.0)
    } else {
        let soft = p.get(s, wp::SOFTNESS, t);
        o.matte_files.push(crate::mattes::Request { outline: w.outline.clone(), soft: (soft[0] + soft[1]) * 0.5, win: o.wins.len() })
    }
    o.wins.push(u)
}
fn window(w: &Window, t: Time, aspect: f32, pts: &mut Vec<[f32; 2]>) -> Option<WinU> {
    let s = schemas::window();
    let p = &w.params;
    let (c, sz, soft) = (p.v2(s, wp::CENTER, t), p.v2(s, wp::SIZE, t), p.get(s, wp::SOFTNESS, t));
    let (tp, ts, tr) = (p.v2(s, wp::TRACK_POS, t), p.f(s, wp::TRACK_SCALE, t), p.f(s, wp::TRACK_ROTATION, t));
    let rot = (p.f(s, wp::ROTATION, t) + tr).to_radians();
    let mut u: WinU = bytemuck::Zeroable::zeroed();
    u.a = [
        match w.kind {
            WindowType::Circle => 0,
            WindowType::Linear => 1,
            WindowType::Polygon | WindowType::Bezier => 2,
            WindowType::Gradient => 4,
            WindowType::Matte | WindowType::Unknown => return None,
        },
        w.op as u32,
        w.invert as u32,
        pts.len() as u32,
    ];
    u.c = [c.x + tp.x, c.y + tp.y, (sz.x * ts).max(1e-4), (sz.y * ts).max(1e-4)];
    u.r = [rot.cos(), rot.sin(), p.f(s, wp::OPACITY, t), aspect];
    u.soft = soft;
    if matches!(w.kind, WindowType::Polygon | WindowType::Bezier) {
        let poly: Vec<[f32; 2]> = if w.kind == WindowType::Polygon { w.points.clone() } else { flatten_bezier(&w.points) };
        if poly.len() < 3 {
            return None;
        }
        // the outline in its own space: aspect-corrected, around its centroid; tracking moves that space
        let (mx, my) = poly.iter().fold((0.0, 0.0), |a, q| (a.0 + q[0], a.1 + q[1]));
        let (mx, my) = (mx / poly.len() as f32, my / poly.len() as f32);
        let own: Vec<[f32; 2]> = poly.iter().map(|q| [(q[0] - mx) * aspect, q[1] - my]).collect();
        let ts = ts.max(1e-3);
        let shape = crate::shape::shape(&own, (soft[0].max(soft[1]) + 1e-4) / ts);
        pts.extend_from_slice(&shape.data);
        u.b = [shape.n, ts.to_bits(), shape.cells, crate::shape::CELLS_PER_SIDE];
        u.c = shape.grid;
        (u.r[0], u.r[1]) = (tr.to_radians().cos() / ts, tr.to_radians().sin() / ts);
        u.soft = [soft[0], soft[1], (mx + tp.x) * aspect, my + tp.y];
    }
    // tilted by tracking: from where it is seen to where shift, size and angle alone have it
    let tracked = pn_vision::geom::Tracked::of(w, t, aspect as f64);
    if let Some(m) = tracked.warp(aspect as f64) {
        let back = m.inverse();
        let c = [(tracked.center[0] + tracked.pose.pos[0]) / aspect as f64, tracked.center[1] + tracked.pose.pos[1], 1.0];
        let k = back.apply(m.apply(c))[2];
        let v = back.0.map(|x| (x / k) as f32);
        if v.iter().all(|x| x.is_finite()) {
            u.a[2] |= (pts.len() as u32 + 1) << 1;
            pts.extend([[v[0], v[1]], [v[2], v[3]], [v[4], v[5]], [v[6], v[7]], [v[8], 0.0]])
        }
    }
    Some(u)
}
/// What tilting by tracking adds to a window at `t`: from where shift, size and angle alone have a place of the frame (0..1) to where it is seen, row by row.
pub fn tilt(w: &Window, t: Time, aspect: f32) -> Option<[f64; 9]> {
    pn_vision::geom::Tracked::of(w, t, aspect as f64).warp(aspect as f64).map(|m| m.0)
}
/// (in handle, vertex, out handle) triples -> closed polyline.
pub fn flatten_bezier(p: &[[f32; 2]]) -> Vec<[f32; 2]> {
    let n = p.len() / 3;
    if n < 2 {
        return vec![];
    }
    let seg = (240 / n).clamp(4, 24);
    let mut out = Vec::with_capacity(n * seg);
    for i in 0..n {
        let (a, b, c, d) = (p[i * 3 + 1], p[i * 3 + 2], p[(i + 1) % n * 3], p[(i + 1) % n * 3 + 1]);
        for k in 0..seg {
            let t = k as f32 / seg as f32;
            let m = 1.0 - t;
            let w = [m * m * m, 3.0 * m * m * t, 3.0 * m * t * t, t * t * t];
            out.push([0, 1].map(|x| a[x] * w[0] + b[x] * w[1] + c[x] * w[2] + d[x] * w[3]))
        }
    }
    out
}
/// Specialized MSL for a program: literal feature flags let the compiler drop everything unused.
pub fn jit_source(ops: &[[u32; 4]]) -> String {
    jit_stage(ops, &[])
}
pub(crate) fn jit_stage(ops: &[[u32; 4]], stores: &[u32]) -> String {
    let mut s = String::from(
        "#define JIT_GRADE 1\ninline float4 grade_program(thread float4* r, float2 uv, constant LayerU& u, constant NodeU* nodes, constant OpU* ops, uint tfk, constant WinU* wins, constant float2* pts, constant float* cv, array<texture3d<float>, 8> luts IMG_PARAM) {\n",
    );
    let mut last = 0;
    for op in ops {
        last = op[2] & 15;
        s += &format!(
            "  r[{last}] = run_op(uint4({}u, {}u, {}u, {}u), r, uv, u, nodes, tfk, wins, pts, cv, luts IMG_ARG);\n",
            op[0], op[1], op[2], op[3]
        )
    }
    s += &format!("  return r[{last}];\n}}\n");
    if !stores.is_empty() {
        s += &format!(
            "#define JIT_STORES {}u\nconstant uint JIT_STORE_REG[{}] = {{{}}};\n",
            stores.len(),
            stores.len(),
            stores.iter().map(|x| format!("{x}u")).collect::<Vec<_>>().join(", ")
        )
    }
    s
}
#[cfg(test)]
mod around {
    use super::*;
    /// What a plan asks of a node is what its whole neighbourhood work says.
    #[test]
    fn a_plan_asks_what_spatial_says() {
        let s = schemas::node();
        for (l, c, n) in [(0.0, 0.0, 2.0), (30.0, 0.0, 2.0), (0.0, 20.0, 1.0), (10.0, 10.0, 0.0), (0.0, 0.0, 0.0), (50.0, 50.0, 3.0)] {
            let mut x = Node { id: 1, ..Default::default() };
            for (id, v) in [("nr_t_luma", l), ("nr_t_chroma", c), ("nr_frames", n)] {
                if let Err(e) = x.params.set(s, id, [v, 0.0, 0.0, 0.0], None) {
                    panic!("{id}: {e:#}")
                }
            }
            let whole = Some(spatial(&x, Time::ZERO)).filter(|s| s.temporal()).map_or(0, |s| s.nr_frames.clamp(0, 3));
            assert_eq!(looks_around(&x, Time::ZERO), whole, "{l} {c} {n}");
            x.params.add_key(s, "nr_t_luma", Keyframe::new(Time::ZERO, 0.0)).unwrap();
            x.params.add_key(s, "nr_t_luma", Keyframe::new(Time::SECOND, 40.0)).unwrap();
            for t in [Time::ZERO, Time::SECOND / 2, Time::SECOND] {
                let whole = Some(spatial(&x, t)).filter(|s| s.temporal()).map_or(0, |s| s.nr_frames.clamp(0, 3));
                assert_eq!(looks_around(&x, t), whole);
            }
        }
    }
}
