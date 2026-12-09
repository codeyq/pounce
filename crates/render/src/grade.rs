//! Compiles a model Grade at a moment in time into GPU data: node uniforms, windows, baked curves, LUT textures and a register program.
pub(crate) use crate::graph::*;
use crate::luts::LutStore;
use crate::sizing::Sizing;
use crate::uniforms::*;
use crate::{Rendering, zones};
use pn_base::*;
use pn_color::*;
use pn_gpu::Tex;
use pn_model::schemas::{self, lp, np, tn, wp};
use pn_model::*;
use std::collections::{HashMap, HashSet};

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
    /// Colours taken to others: `NodeU::spare`, `warp::bake`.
    pub const WARP: u32 = 67108864;
    /// Vectors of hue: `slice::bake`, its place in `NodeU::mixer[3]`.
    pub const SLICE: u32 = 134217728;
    /// Exposure and contrast of a picture that was made for a display, and its colours stay inside of it: `pictures::bake`, its place in `NodeU::mixer[3]`.
    pub const PICTURE: u32 = 268435456;
    /// With `BOOST`: less of skin.
    pub const SKIN: u32 = 536870912;
    /// The qualifier is given the picture as it is seen (`keyed`).
    pub const SEEN: u32 = 1073741824;
    /// Of `HUECURVES`: hues that do not depend on the light.
    pub const BRIGHT: u32 = 2147483648;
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
    /// How far motion is looked for.
    pub nr_range: pn_model::FlowRange,
    /// One strength of both, per cent (`nr_ml`): over time and in the frame, wherever the node sets neither itself.
    pub nr_both: f32,
    /// How much of what the network finds, per cent: before the rest, and instead of what the node does over time.
    pub nr_net: f32,
}
impl Spatial {
    /// It compares with other frames.
    pub fn temporal(&self) -> bool {
        self.own_temporal() || self.nr_both > 0.0 || self.nr_net > 0.0
    }
    /// Frames on each side that are looked at.
    pub fn looks(&self) -> i32 {
        let own = if self.own_temporal() { self.nr_frames } else { 0 };
        if self.nr_net > 0.0 || own == 0 && self.nr_both > 0.0 { own.max(BOTH_LOOKS) } else { own }
    }
    pub fn own_temporal(&self) -> bool {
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
    /// The picture of this node is one by itself (`parts`).
    pub keep: Option<Id>,
    /// Where white is, in stops above middle grey.
    pub white: f32,
    /// Where the file ends that the picture is of, the same way (`Plan::full_of`).
    pub full: f32,
    /// A photograph with light above white, for a display that has it.
    pub above: bool,
    /// From places of the frame to places of the picture that lies there (0..1), for windows that lie on it. None: none does, or there is no picture.
    pub picture: Option<[f64; 9]>,
}
/// Where a picture of light is white as it is shown, and one that was made for a display.
pub const SCENE_WHITE: f32 = 5.2;
pub const DISPLAY_WHITE: f32 = 2.474;
/// Some window of a grade lies on the picture.
pub(crate) fn on_picture(g: &Grade) -> bool {
    g.nodes.iter().flat_map(|n| &n.windows).any(|w| w.on_picture > 0.0)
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
    compile_env(g, t, &Env { space, aspect, shown: Rendering::default(), key: None, keep: None, white: SCENE_WHITE, full: SCENE_WHITE, above: false, picture: None }, store)
}
/// Highlights and shadows go by what is around a place as it is seen.
fn tone_near(n: &Node, t: Time) -> bool {
    let s = schemas::node();
    n.params.b(s, np::TONE_SEEN, t) && [np::HIGHLIGHTS, np::SHADOWS].iter().any(|i| n.params.f(s, *i, t) != 0.0)
}
/// Cheap test: can this grade contain neighbourhood work at all?
pub(crate) fn may_be_staged(g: &Grade, t: Time) -> bool {
    let s = schemas::node();
    g.nodes.iter().any(|n| {
        n.enabled
            && match n.kind {
                NodeType::Fx => true,
                NodeType::Corrector => {
                    spatial(n, t).any() || !over(n, t).is_empty() || n.params.f(s, np::KEY_BLUR, t) > 0.0 || crate::fx::spatial::Finesse::of(n, t).spatial() || Sizing::node(n, t).is_some() || mattes::matte(n).is_some() || [np::KEEP_ENDS, np::SLICE_EVEN].iter().any(|i| n.params.b(s, *i, t)) || tone_near(n, t) || n.params.b(s, np::QUAL_ON, t) && n.params.b(s, np::QUAL_SEEN, t)
                }
                _ => false,
            }
    })
}
/// The node that all branches come from, the nearest one (0 = the source): what reaches each of them by any way, farthest along.
fn branch_point(g: &Grade, inputs: &[Id], order: &[&Node]) -> Id {
    let above = |id: Id| -> HashSet<Id> {
        let (mut seen, mut todo) = (HashSet::from([0]), vec![id]);
        while let Some(i) = todo.pop() {
            if seen.insert(i) {
                todo.extend(g.node(i).iter().flat_map(|n| &n.inputs).copied())
            }
        }
        seen
    };
    let Some(all) = inputs.iter().map(|i| above(*i)).reduce(|a, b| a.intersection(&b).copied().collect()) else { return 0 };
    order.iter().rev().map(|n| n.id).find(|i| all.contains(i)).unwrap_or(0)
}
/// What a corrector lays over the picture where it works, as effects that a whole photograph has too: less haze, clarity and texture, grain.
fn over(n: &Node, t: Time) -> Vec<Effect> {
    const ALL: [&str; 4] = ["dehaze", "clarity", "texture", "grain"];
    // (one look at the parameters that are set is all that it costs)
    if n.kind != NodeType::Corrector || !n.params.iter().any(|p| ALL.contains(&&*p.id)) {
        return vec![];
    }
    let s = schemas::node();
    let one = |kind: &str, values: &[(&str, f32)]| {
        let (mut e, sc) = (Effect::new(n.id, kind), schemas::video_fx(kind)?);
        schemas::begin(kind, &mut e.params);
        values.iter().for_each(|(k, v)| drop(e.params.set_f(sc, k, *v)));
        Some(e)
    };
    let [haze, clear, fine, grain] = [np::DEHAZE, np::CLARITY, np::TEXTURE, np::GRAIN].map(|i| n.params.f(s, i, t));
    let mut v = vec![];
    if haze != 0.0 {
        v.extend(one("dehaze", &[("amount", haze), ("method", 1.0)]))
    }
    if clear != 0.0 || fine != 0.0 {
        v.extend(one("clarity", &[("clarity", clear), ("texture", fine), ("method", 1.0)]))
    }
    if grain > 0.0 {
        v.extend(one("film_grain", &[("amount", grain)]))
    }
    v
}
fn effect_of(n: &Node) -> Effect {
    Effect { params: n.params.clone(), ..Effect::new(n.id, &n.fx) }
}
/// The frames on each side that one strength of both looks at.
pub(crate) const BOTH_LOOKS: i32 = 2;
/// The frames on each side that the noise reduction of a node looks at: `Spatial::temporal` of it without the rest, for the plan of every frame.
fn looks_around(n: &Node, t: Time) -> i32 {
    let (s, p) = (schemas::node(), &n.params);
    let own = if p.f(s, np::NR_T_LUMA, t) <= 0.0 && p.f(s, np::NR_T_CHROMA, t) <= 0.0 { 0 } else { p.i(s, np::NR_FRAMES, t).clamp(0, 3) };
    if p.f(s, np::NR_NET, t) > 0.0 || own == 0 && p.f(s, np::NR_ML, t) > 0.0 { own.max(BOTH_LOOKS) } else { own }
}
/// Largest number of neighbour frames (each side) any active node asks for.
pub(crate) fn temporal_frames(g: &Grade, t: Time) -> i32 {
    let g = &*pn_model::edit::compound::flat(g);
    let of = |n: &&Node| match n.kind {
        NodeType::Corrector => Some(looks_around(n, t)),
        NodeType::Fx => Some(crate::fx::reach(&effect_of(n), t)),
        _ => None,
    };
    topo(g).iter().filter(|n| n.enabled).filter_map(of).max().unwrap_or(0)
}
pub fn compile_env(g: &Grade, t: Time, env: &Env, store: &LutStore) -> Compiled {
    // (what reaches here is flat already, but for a grade given as it is)
    let g = &*pn_model::edit::compound::flat(g);
    let mut o = Compiled::default();
    let mut vals = vec![Val::Source];
    let mut map: HashMap<Id, Vid> = HashMap::from([(0, SOURCE)]);
    // where the file ends in what comes out of a node
    let mut full: HashMap<Id, f32> = HashMap::new();
    let order = topo(g);
    let channels = splitter_channels(g, &order);
    let (space, aspect, picture) = (env.space, env.aspect, env.picture);
    for n in &order {
        let n: &Node = n;
        let ch = channels.get(&n.id).copied();
        let end = n.inputs.first().and_then(|i| full.get(i)).copied().unwrap_or(env.full);
        full.insert(n.id, end);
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
        let key_read = g.nodes.iter().any(|m| m.key_in == n.id || (m.kind == NodeType::Layer && m.inputs.contains(&n.id))) || gives_alpha(n, t);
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
        let mut key = (n.key_in != 0).then(|| *map.get(&n.key_in).unwrap_or(&SOURCE));
        if mattes::matte(n).is_some() {
            // (connected too: the key is what both have)
            let x = push(&mut vals, Val::Work(Work::External(n.id, n.params.i(schemas::node(), np::MATTE_CHANNEL, t)), SOURCE));
            key = Some(key.map_or(x, |k| push(&mut vals, Val::Op(PixOp { ty: 13, node: 0, src: vec![k, x], key: None, n: 2, blend: 0, w: 0 }))))
        }
        let out = match n.kind {
            NodeType::Corrector => {
                let a = src(0, &mut vals);
                let (mut u, mut f, end) = corrector(n, t, space, (aspect, env.white, env.above, end), picture, store, &mut o);
                // (where it works on a part alone the rest is as it was)
                if f & (fl::QUAL | fl::WIN) == 0 && key.is_none() {
                    full.insert(n.id, end);
                }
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
                let size = Sizing::node(n, t);
                let over = over(n, t);
                let plain = !sp.any() && over.is_empty();
                if f & !(fl::QUAL | fl::SEEN | fl::WIN | fl::KEYIN) == 0 && plain && size.is_none() && !(key_out && key_read) && env.key != Some(n.id) {
                    let r = passed(a, &mut vals, &mut o);
                    map.insert(n.id, r);
                    continue;
                }
                u.win[3] = f;
                let own = Own::of(n, space, t, &mut o.warnings);
                let node = o.nodes.len() as u32;
                let fine = crate::fx::spatial::Finesse::of(n, t);
                let fix_qual = f & fl::QUAL != 0 && fine.spatial();
                let fix_key = sp.key_blur > 0.0 && f & (fl::QUAL | fl::WIN | fl::KEYIN) != 0;
                o.put(u);
                let own = own.map(|w| w.put(u, &mut o));
                // the light and the colours around a place say what highlights, shadows and the mixer do there
                let sight = own.is_none() && u.mixer[3][2] < 0.0 && tone_near(n, t);
                // (what is around takes the place of the picture that the key is made of: it is made before)
                let key_first = sight && f & fl::QUAL != 0;
                let even = own.is_none() && f & fl::QUAL == 0 && (f & fl::SLICE != 0 && u.mixer[3][1] > 0.0 || u.mixer[3][2] > 0.0) || sight;
                let around = || Work::Around(if sight { Near::Fine } else if u.mixer[3][2] > 0.0 { Near::Alike } else { Near::Not }, u.mixer[3][1] > 0.0);
                if even && !key_first && plain && !fix_key && size.is_none() {
                    let c = push(&mut vals, Val::Work(around(), a));
                    push(&mut vals, Val::Op(PixOp { ty: 5, node, src: vec![a, a, c, a], key, n: 1, blend: 0, w: f }))
                } else if own.is_none() && plain && !fix_qual && !fix_key && !even && size.is_none() && f & fl::SEEN == 0 {
                    push(&mut vals, Val::Op(PixOp { ty: 0, node, src: vec![a], key, n: 1, blend: 0, w: f }))
                } else {
                    // input -> sizing -> noise reduction -> detail -> corrector; the key looks at the denoised input and everything is mixed over the untouched input
                    let m = size.map_or(a, |x| push(&mut vals, Val::Work(Work::Size(x, false), a)));
                    // a key that moves too is made of the picture before that
                    let moves = size.filter(|_| key_out && n.params.b(schemas::node(), np::KEY_MOVES, t));
                    let into = own.as_ref().map_or(m, |w| if sp.denoise() || sp.detail() { w.into(m, &mut vals) } else { m });
                    let d = if sp.denoise() { push(&mut vals, Val::Work(Work::Denoise(sp.clone()), into)) } else { into };
                    let p = if sp.detail() { push(&mut vals, Val::Work(Work::Detail(sp.clone()), d)) } else { d };
                    let (p, d) = match &own {
                        Some(w) if sp.denoise() || sp.detail() => (w.back(p, &mut vals), if sp.denoise() { w.back(d, &mut vals) } else { m }),
                        _ => (p, d),
                    };
                    let p = over.into_iter().fold(p, |p, e| push(&mut vals, Val::Work(Work::Fx(e), p)));
                    // what the node does to colours it does here, in its own space; the key is made of the picture as it is
                    let p = own.as_ref().map_or(p, |w| w.graded(p, a, f, &mut vals));
                    let f = if own.is_some() { f & (fl::QUAL | fl::SEEN | fl::WIN | fl::KEYIN) } else { f };
                    let looked = if moves.is_some() { a } else { d };
                    // of a photograph what is seen of it, without its grain
                    let seen = (f & fl::SEEN != 0).then(|| {
                        let x = o.nodes.len() as u32;
                        o.put(crate::keyed::xform(space, env.white).into());
                        let calm = push(&mut vals, Val::Work(Work::Calm, looked));
                        push(&mut vals, Val::Op(PixOp { ty: 4, node: x, src: vec![calm], key: None, n: 1, blend: 0, w: 0 }))
                    });
                    let looked = seen.unwrap_or(looked);
                    let (mut ext, mut fl_) = (a, f);
                    if fix_qual {
                        let raw = push(
                            &mut vals,
                            Val::Op(PixOp { ty: 8, node, src: vec![a, a, looked, a], key: None, n: 1, blend: 0, w: f & (fl::QUAL | fl::SEEN) | fl::RAWQ }),
                        );
                        ext = push(&mut vals, Val::Work(Work::Matte(fine), raw));
                        fl_ |= fl::EXTQ;
                    }
                    if fix_key || key_first || moves.is_some() {
                        let mut k = push(
                            &mut vals,
                            Val::Op(PixOp {
                                ty: 8,
                                node,
                                src: vec![a, a, looked, ext],
                                key,
                                n: 1,
                                blend: 0,
                                w: fl_ & (fl::QUAL | fl::SEEN | fl::WIN | fl::KEYIN | fl::EXTQ),
                            }),
                        );
                        if fix_key {
                            k = push(&mut vals, Val::Work(Work::KeyBlur(sp.key_blur), k))
                        }
                        ext = moves.map_or(k, |x| push(&mut vals, Val::Work(Work::Size(x, true), k)));
                        fl_ = (fl_ & !fl::EXTQ) | fl::EXTK;
                    }
                    let d = if even && (sight || size.is_none()) { push(&mut vals, Val::Work(around(), a)) } else { seen.unwrap_or(d) };
                    let o = push(&mut vals, Val::Op(PixOp { ty: 5, node, src: vec![p, a, d, ext], key, n: 1, blend: 0, w: fl_ }));
                    if size.is_some() { push(&mut vals, Val::Op(PixOp { ty: 12, node, src: vec![o, a, m], key: None, n: 3, blend: 0, w: 0 })) } else { o }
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
                if n.kind == NodeType::Parallel && n.params.i(s, lp::JOIN, t) == 1 {
                    // what each branch changes of where they all begin, added up
                    let base = *map.get(&branch_point(g, &n.inputs, &order)).unwrap_or(&SOURCE);
                    let mut acc = push(&mut vals, Val::Op(PixOp { ty: 9, node, n: ins.len().min(4) as u32, src: ins[..ins.len().min(4)].to_vec(), key: None, blend: 0, w: 0 }));
                    for c in ins[ins.len().min(4)..].chunks(3) {
                        let mut v = vec![acc];
                        v.extend_from_slice(c);
                        acc = push(&mut vals, Val::Op(PixOp { ty: 9, node, n: v.len() as u32, src: v, key: None, blend: 0, w: 0 }))
                    }
                    push(&mut vals, Val::Op(PixOp { ty: 11, node, n: 2, src: vec![base, acc], key: None, blend: 0, w: ins.len() as u32 }))
                } else if n.kind == NodeType::Parallel {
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
            // (none in a flat graph)
            NodeType::Compound => src(0, &mut vals),
            NodeType::Transform => {
                let mut v = src(0, &mut vals);
                if let Some((mut x, aces)) = transform_node(n, t, env, &mut o.warnings) {
                    let node = o.nodes.len() as u32;
                    let ty = if aces.is_some() { 14 } else { 4 };
                    if let Some(a) = aces {
                        x.mode[3] = o.curves.len() as f32;
                        o.curves.extend(a.rows().iter().flatten());
                    }
                    o.put(x.into());
                    v = push(&mut vals, Val::Op(PixOp { ty, node, src: vec![v], key: None, n: 1, blend: 0, w: 0 }));
                }
                if !n.lut.is_empty() {
                    let (u, f, _) = corrector(n, t, space, (aspect, env.white, env.above, end), picture, store, &mut o);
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
                let mut f = windows(n, t, aspect, picture, &mut u, &mut o);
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
        let out = if env.keep == Some(n.id) { push(&mut vals, Val::Work(Work::Keep, out)) } else { out };
        map.insert(n.id, out);
    }
    let mut out = *map.get(&g.output).unwrap_or(&SOURCE);
    if let Some(v) = env.key.and_then(|k| map.get(&k).copied()) {
        // the key of a node travels in its alpha
        vals.push(Val::Op(PixOp { ty: 7, node: 0, src: vec![v], key: None, n: 1, blend: 0, w: 3 }));
        out = vals.len() - 1;
    }
    else {
        // keys that are what there is of the clip
        let keys: Vec<Vid> = order.iter().filter(|n| gives_alpha(n, t)).filter_map(|n| map.get(&n.id).copied()).collect();
        if let Some(k) = keys.into_iter().reduce(|a, b| {
            vals.push(Val::Op(PixOp { ty: 13, node: 0, src: vec![a, b], key: None, n: 2, blend: 0, w: 0 }));
            vals.len() - 1
        }) {
            // (an effect that is the last node has already said how much of the picture there is)
            vals.push(Val::Op(PixOp { ty: if o.alpha { 13 } else { 17 }, node: 0, src: vec![out, k], key: None, n: 2, blend: 0, w: 0 }));
            out = vals.len() - 1;
            o.alpha = true
        }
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
/// The key of a node is what there is of the clip.
fn gives_alpha(n: &Node, t: Time) -> bool {
    n.enabled && n.kind == NodeType::Corrector && n.params.b(schemas::node(), np::ALPHA_OUT, t)
}
/// Light of the space of a node -> XYZ, white at 1, 1, 1.
fn to_lab(g: Gamut) -> Mat3 {
    let w = pn_color::white_xyz(g.white());
    Mat3::diag(1.0 / w[0], 1.0 / w[1], 1.0 / w[2]).mul(&g.to_xyz())
}
/// What a node works on when that is not the numbers of the working space, or not all of its channels.
struct Own {
    /// There, and back; None: the numbers of the working space.
    ways: Option<(XformU, XformU)>,
    /// What contrast turns about there where no pivot is set; None: one is.
    grey: Option<f32>,
    /// Channels that it changes, bit by bit.
    channels: u32,
    /// Its channels are light of three colours (not lightness and two opponents).
    rgb: bool,
}
impl Own {
    fn of(n: &Node, space: ColorSpace, t: Time, warnings: &mut Vec<String>) -> Option<Own> {
        let s = schemas::node();
        let on = |i: usize| n.params.b(s, i, t) as u32;
        let channels = on(np::CHANNEL_1) | on(np::CHANNEL_2) << 1 | on(np::CHANNEL_3) << 2;
        let id = n.params.str(s, np::NODE_SPACE);
        let (ways, grey, rgb) = match id {
            "lab" => {
                let m = to_lab(space.gamut);
                let plain = xform_to(space, space, Rendering::default());
                let way = |mode: f32, m: Mat3| XformU { m: m.msl(), mode: [mode, 0.0, 0.0, 0.0], ..plain };
                (Some((way(5.0, m), way(6.0, m.inverse()))), 0.5, false)
            }
            _ => {
                let to = named_space(id, space, warnings);
                let way = |a, b| xform(a, b, 0, false, Rendering::default()).map(|x| x.0);
                (way(space, to).zip(way(to, space)), pivot_auto(to), true)
            }
        };
        let grey = (n.params.f(s, np::PIVOT, t) <= 0.0).then_some(grey);
        (ways.is_some() || channels != 7).then_some(Own { ways, grey, channels, rgb })
    }
    /// The nodes that its operations read.
    fn put(self, u: NodeU, o: &mut Compiled) -> OwnAt {
        let ways = self.ways.map(|(to, from)| {
            let at = o.nodes.len() as u32;
            o.put(to.into());
            o.put(from.into());
            (at, at + 1)
        });
        // whole: the key and the mix of the node come at the end
        let mut whole = NodeU { key: [1.0, 0.0, 0.0, 1.0], ..u };
        let outside = o.nodes.len() as u32;
        o.put(whole);
        whole.tone[1] = self.grey.filter(|_| ways.is_some()).unwrap_or(u.tone[1]);
        let inside = o.nodes.len() as u32;
        o.put(whole);
        OwnAt { ways, outside, inside, channels: self.channels, rgb: self.rgb }
    }
}
struct OwnAt {
    ways: Option<(u32, u32)>,
    outside: u32,
    inside: u32,
    channels: u32,
    rgb: bool,
}
impl OwnAt {
    fn op(&self, vals: &mut Vec<Val>, ty: u32, node: u32, src: Vec<Vid>, w: u32) -> Vid {
        vals.push(Val::Op(PixOp { ty, node, n: src.len() as u32, src, key: None, blend: 0, w }));
        vals.len() - 1
    }
    fn into(&self, v: Vid, vals: &mut Vec<Val>) -> Vid {
        self.ways.map_or(v, |w| self.op(vals, 4, w.0, vec![v], 0))
    }
    fn back(&self, v: Vid, vals: &mut Vec<Val>) -> Vid {
        self.ways.map_or(v, |w| self.op(vals, 4, w.1, vec![v], 0))
    }
    /// What the node does to the picture `p`, of which `a` is what came in: light where it is, numbers (mixer, wheels, contrast, curves of channels) in its
    /// space, the rest where it is; then the channels that it changes.
    fn graded(&self, p: Vid, a: Vid, f: u32, vals: &mut Vec<Val>) -> Vid {
        let light = f & (fl::BALANCE | fl::HDR | fl::RECOV | if self.rgb { 0 } else { fl::MIXER });
        let numbers = f & (fl::LGG | fl::GAMMA | fl::OFFSET | fl::CONTRAST | fl::CURVE_RGB | if self.rgb { fl::LUMMIX | fl::CURVE_Y | fl::MIXER } else { 0 });
        let rest = f & !(light | numbers | fl::QUAL | fl::SEEN | fl::WIN | fl::KEYIN | if self.rgb { 0 } else { fl::LUMMIX });
        let colours = |f: u32| f & !(fl::TONE | fl::BRIGHT) != 0;
        let mut v = p;
        if colours(light) {
            v = self.op(vals, 0, self.outside, vec![v], light)
        }
        if colours(numbers) {
            v = self.into(v, vals);
            v = self.op(vals, 0, self.inside, vec![v], numbers);
            v = self.back(v, vals);
        }
        if colours(rest) {
            v = self.op(vals, 0, self.outside, vec![v], rest)
        }
        if self.channels == 7 {
            return v;
        }
        let (x, was) = (self.into(v, vals), self.into(a, vals));
        let m = self.op(vals, 16, 0, vec![x, was], self.channels);
        self.back(m, vals)
    }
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
fn transform_node(n: &Node, t: Time, env: &Env, warnings: &mut Vec<String>) -> Option<Xform> {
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
/// A conversion, and what it reads where it renders by ACES 2.0.
pub(crate) type Xform = (XformU, Option<std::sync::Arc<pn_color::aces2::Aces2>>);
/// Conversion between spaces with tone mapping (0 none, 1 rendering, 2 inverse rendering) and gamut compression. None: identity.
pub(crate) fn xform(a: ColorSpace, b: ColorSpace, mode: i32, gamut: bool, r: Rendering) -> Option<Xform> {
    if a == b && mode == 0 && !gamut {
        return None;
    }
    let r = Rendering { drt: if r.drt == Drt::None { Drt::Pounce } else { r.drt }, ..r };
    let plain = xform_to(a, b, r);
    let params = match mode {
        1 => r.params(a.gamut, b),
        2 => r.params(b.gamut, a),
        _ => return Some((XformU { mode: [0.0, gamut as u8 as f32, 0.0, 0.0], ..plain }, None)),
    };
    let u = XformU {
        from_display: params.to_display.inverse().msl(),
        drt: DrtU::new(&params),
        mode: [mode as f32, gamut as u8 as f32, 0.0, 0.0],
        ..plain
    };
    Some((u, params.aces))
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
        nr_range: [FlowRange::Small, FlowRange::Medium, FlowRange::Large][n.params.i(s, np::NR_RANGE, t).clamp(0, 2) as usize],
        nr_both: f(np::NR_ML),
        nr_net: f(np::NR_NET),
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
/// The key by volume: the colours of the strokes in the axes of its space, those that are in it first. In place of the ranges: where they lie in the table and how
/// many there are, reach and softness, the direction of its colour and how much of it goes.
fn volume_key(n: &Node, t: Time, space: ColorSpace, u: &mut NodeU, o: &mut Compiled) {
    let s = schemas::node();
    let sp = n.params.i(s, np::QUAL_SPACE, t) as usize;
    let of = |sub: bool| -> Vec<[f32; 3]> { n.strokes.iter().filter(|x| x.sub == sub).flat_map(|x| x.colors.iter().copied()).collect() };
    let (mut add, mut sub) = (of(false), of(true));
    // (evenly, when there are too many)
    for v in [&mut add, &mut sub] {
        if v.len() > MAX_KEY_COLORS / 2 {
            *v = (0..MAX_KEY_COLORS / 2).map(|i| v[i * v.len() / (MAX_KEY_COLORS / 2)]).collect()
        }
    }
    let at = o.curves.len();
    o.curves.extend(add.iter().chain(&sub).flat_map(|c| key_axes(sp, *c)));
    let f = |i: usize| n.params.f(s, i, t);
    u.qual[0] = [at as f32, add.len() as f32, sub.len() as f32, sp as f32];
    u.qual[1] = [f(np::QUAL_SIZE).max(0.0), f(np::QUAL_SOFT).max(0.0), 0.0, 0.0];
    let k = (f(np::QUAL_DESPILL) / 100.0).clamp(0.0, 1.0);
    u.qual[2] = [0.0; 4];
    if k > 0.0 && !add.is_empty() {
        let m: [f64; 3] = std::array::from_fn(|c| add.iter().map(|x| x[c] as f64).sum::<f64>() / add.len() as f64);
        let code = unseen(space, m);
        let y = 0.2126 * code[0] + 0.7152 * code[1] + 0.0722 * code[2];
        let d = code.map(|c| c - y);
        let len = d.iter().map(|x| x * x).sum::<f64>().sqrt();
        if len > 1e-4 {
            u.qual[2] = [(d[0] / len) as f32, (d[1] / len) as f32, (d[2] / len) as f32, k]
        }
    }
}
/// A colour as the qualifier sees it, in the axes of a space: distances are measured there. rgb: as it is; yuv: luma at half its height, Cb and Cr; lab: Oklab of
/// the light of it, lightness at half, the hue plane at 2.5; hsl: a disc of hue and saturation and half the value.
pub fn key_axes(space: usize, c: [f32; 3]) -> [f32; 3] {
    let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
    match space {
        1 => [0.5 * y, (c[2] - y) / 1.8556, (c[0] - y) / 1.5748],
        2 => {
            let l = OK_CONES.apply(c.map(|v| (v.max(0.0) as f64).powf(2.2))).map(f64::cbrt);
            [0.5 * (0.2104542553 * l[0] + 0.7936177850 * l[1] - 0.0040720468 * l[2]), 2.5 * (1.9779984951 * l[0] - 2.4285922050 * l[1] + 0.4505937099 * l[2]), 2.5 * (0.0259040371 * l[0] + 0.7827717662 * l[1] - 0.8086757660 * l[2])].map(|v| v as f32)
        }
        3 => {
            let (mx, mn) = (c[0].max(c[1]).max(c[2]), c[0].min(c[1]).min(c[2]));
            let d = mx - mn;
            let h = if d < 1e-9 { 0.0 } else if mx == c[0] { ((c[1] - c[2]) / d).rem_euclid(6.0) / 6.0 } else if mx == c[1] { ((c[2] - c[0]) / d + 2.0) / 6.0 } else { ((c[0] - c[1]) / d + 4.0) / 6.0 };
            let x = ((mx * 255.0 - 1.0).clamp(0.0, 1.0)).powi(2) * (3.0 - 2.0 * (mx * 255.0 - 1.0).clamp(0.0, 1.0));
            let s = if mx > 1e-9 { d / mx * x } else { 0.0 };
            let a = h * std::f32::consts::TAU;
            [0.5 * s * a.cos(), 0.5 * s * a.sin(), 0.5 * mx]
        }
        _ => c,
    }
}
/// The code of a space that the qualifier sees as this colour (`key_color` of the shader, the other way; on a display of Rec.709).
fn unseen(space: ColorSpace, c: [f64; 3]) -> [f64; 3] {
    if matches!(space.tf, Transfer::Gamma22 | Transfer::Gamma24 | Transfer::Gamma26 | Transfer::Srgb | Transfer::Rec709Oetf) {
        return c;
    }
    let l = c.map(|k| {
        let y = k.clamp(0.0, 1.0).powf(1.0 / 0.4545);
        0.8 * y / (1.35 - y) / 1.6
    });
    Gamut::Rec709.to(space.gamut).apply(l).map(|v| space.tf.encode(v))
}
const HDR_ZONES: [usize; 6] = [np::HDR_BLACK, np::HDR_DARK, np::HDR_SHADOW, np::HDR_LIGHT, np::HDR_HIGH, np::HDR_SPEC];
/// Oklab: linear Rec.709 to its cones, their cube roots to lightness and the two axes of the hue plane.
pub(crate) const OK_CONES: Mat3 = Mat3([0.4122214708, 0.5363325363, 0.0514459929, 0.2119034982, 0.6806995451, 0.1073969566, 0.0883024619, 0.2817188376, 0.6299787005]);
/// How far a place of a wheel lies from grey in the hue plane, as a share of the lightness: the colour that the same stops of each channel make of a grey.
pub fn wheel_hue(x: f32, y: f32) -> [f32; 2] {
    let w = wheel_to_rgb(x, y).map(|w| (2.0 * w as f64).exp2());
    let c = OK_CONES.apply(w).map(f64::cbrt);
    let l = 0.2104542553 * c[0] + 0.7936177850 * c[1] - 0.0040720468 * c[2];
    let a = 1.9779984951 * c[0] - 2.4285922050 * c[1] + 0.4505937099 * c[2];
    let b = 0.0259040371 * c[0] + 0.7827717662 * c[1] - 0.8086757660 * c[2];
    [(a / l) as f32, (b / l) as f32]
}
/// The wheels in the hue plane of Oklab: exposure in stops of all channels alike, balance a colour that is added at the lightness of the picture, saturation
/// about grey. -1: they do nothing. The table is followed by the matrices to the cones and back, and what luminance is made of.
fn perceptual_wheels(g: &dyn Fn(usize) -> [f32; 4], space: ColorSpace, u: &mut NodeU, o: &mut Compiled) -> i32 {
    let (zones, all) = (HDR_ZONES.map(g), g(np::HDR_GLOBAL));
    let still = [0.0, 0.0, 0.0, 1.0];
    if zones.iter().all(|z| *z == still) && all == still {
        return -1;
    }
    let part = |z: [f32; 4]| {
        let h = wheel_hue(z[0], z[1]);
        [h[0], h[1], z[3].max(0.0)]
    };
    let table = zones::Shared::new(g(np::HDR_RANGES), g(np::HDR_RANGES2)).bake(zones.map(|z| z[2]), zones.map(part));
    let at = o.curves.len() as i32;
    o.curves.extend(table);
    let to = OK_CONES.mul(&space.gamut.to(Gamut::Rec709));
    o.curves.extend(to.0.iter().chain(&to.inverse().0).chain(&space.gamut.luma()).map(|v| *v as f32));
    o.curves.extend([0.0; 3]);
    let p = part(all);
    u.hdr_global = [all[2], p[0], p[1], p[2]];
    u.log_range[3] = 1.0;
    at
}
/// Its numbers, what it does (`fl`), and where the file ends in what comes out of it (stops; `end`: in what goes in).
fn corrector(n: &Node, t: Time, space: ColorSpace, (aspect, white, above, mut end): (f32, f32, bool, f32), picture: Option<[f64; 9]>, store: &LutStore, o: &mut Compiled) -> (NodeU, u32, f32) {
    let s = schemas::node();
    let mut u = NodeU::default_();
    let mut f = 0u32;
    if n.kind == NodeType::Corrector {
        let g = |i: usize| n.params.get(s, i, t);
        let v = |i: usize| n.params.f(s, i, t);
        let (mut ex, tp, ti) = (v(np::EXPOSURE), v(np::TEMP), v(np::TINT));
        let mut ct = v(np::CONTRAST);
        let four = [np::HIGHLIGHTS, np::SHADOWS, np::WHITES, np::BLACKS].map(|i| (v(i) / 100.0).clamp(-1.0, 1.0));
        let seen = n.params.b(s, np::TONE_SEEN, t) && four != [0.0; 4];
        let made = white <= DISPLAY_WHITE;
        // (a node that works on numbers of its own has nothing of it)
        if (n.params.b(s, np::KEEP_HUE, t) || seen && (ex, ct) == (0.0, 1.0)) && made && n.params.str(s, np::NODE_SPACE).is_empty() {
            f |= fl::PICTURE;
            let pv = v(np::PIVOT);
            let pivot = if pv > 0.0 { space.tf.decode(pv as f64) as f32 } else { 0.18 };
            u.mixer[3][3] = crate::pictures::bake(space.gamut, ex, ct, pivot, above, &mut o.curves) as f32;
            end = (crate::pictures::tone(0.18 * (end as f64).exp2(), ex as f64, ct as f64, pivot as f64, above) / 0.18).log2() as f32;
            (ex, ct) = (0.0, 1.0)
        }
        end += ex;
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
        let mut zone_table = -1;
        let perceptual = n.params.i(s, np::HDR_SPACE, t) == 1;
        if perceptual {
            zone_table = perceptual_wheels(&g, space, &mut u, o);
            if zone_table >= 0 {
                f |= fl::HDR
            }
        }
        // zones and recovery are one curve: together, too, they must not turn tones around
        let wheel = |z: [f32; 4]| wheel_to_rgb(z[0], z[1]).map(|w| w * 2.0 + z[2]);
        let (r1, r2) = (g(np::HDR_RANGES), g(np::HDR_RANGES2));
        let mut tone = zones::Zones::default();
        for (i, z) in HDR_ZONES.into_iter().enumerate().filter(|_| !perceptual) {
            let z = g(z);
            tone.add(if i < 3 { r1[i] } else { r2[i - 3] }, r1[3].max(0.05), i >= 3, wheel(z), z[3].max(0.0));
        }
        if seen {
            f |= fl::RECOV;
            u.mixer[3][2] = -(o.curves.len() as f32 + 1.0);
            end = crate::tones::bake(space.gamut, made, end, &four, &mut o.curves)
        }
        let of = |i: usize| if seen { 0.0 } else { v(i) };
        let (rs, rh) = (of(np::SHADOWS) / 100.0 * 2.0, of(np::HIGHLIGHTS) / 100.0 * 2.0);
        // whites and blacks are steps of the same curve
        let ends = [(of(np::WHITES) / 100.0 * 1.5, 1.9, 1.1, true), (of(np::BLACKS) / 100.0 * 2.0, -3.6, 1.6, false)];
        if perceptual && zone_table >= 0 {
            // the wheels have a table of their own: what the ends do to exposure goes into it
            for (stops, at, half, light) in ends.into_iter().filter(|e| e.0 != 0.0) {
                let s = zones::Step { at, half, amount: [0.0; 3] };
                for i in 0..zones::N {
                    let w = s.weight(zones::FIRST + zones::SPAN * i as f32 / (zones::N - 1) as f32);
                    o.curves[zone_table as usize + i * 4] += stops * if light { w } else { 1.0 - w }
                }
            }
        } else {
            for (stops, at, half, light) in ends.into_iter().filter(|e| e.0 != 0.0) {
                tone.add(at, half, light, [stops; 3], 1.0)
            }
        }
        let keep = n.params.b(s, np::KEEP_ENDS, t) && (rs != 0.0 || rh != 0.0);
        let (rs, rh) = if keep {
            // a table of its own: it is read by how bright it is around a place
            f |= fl::RECOV;
            u.mixer[3][2] = o.curves.len() as f32 + 1.0;
            let mut z = zones::Zones::default();
            z.between(rh, rs, white);
            o.curves.extend(z.bake());
            (0.0, 0.0)
        } else {
            (rs, rh)
        };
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
        if !perceptual && z != [0.0, 0.0, 0.0, 1.0] {
            f |= fl::HDR;
            let w = wheel(z);
            u.hdr_global = [w[0], w[1], w[2], z[3].max(0.0)]
        }
        let (pv, sa, bo) = (v(np::PIVOT), v(np::SAT), v(np::COLOR_BOOST) / 100.0);
        if ct != 1.0 {
            f |= fl::CONTRAST
        }
        if sa != 1.0 {
            f |= fl::SAT
        }
        if bo != 0.0 {
            f |= fl::BOOST;
            if n.params.b(s, np::SPARE_SKIN, t) {
                f |= fl::SKIN
            }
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
            let more = u.mixer[3];
            u.mixer = m4(&m);
            u.mixer[3] = more
        }
        u.lut_info[2] = (keep && !mono) as u8 as f32;
        // curves
        let share = g(np::CURVE_MIX).map(|x| (x / 100.0).clamp(0.0, 1.0));
        // (between two keys: the curves of both, value by value)
        let (cv, next, far) = n.curves_between(t);
        let mut put = |kind: CurveKind, hue: bool, periodic: bool, share: f32| -> i32 {
            let still = |pts: &Curve| pts.is_empty() || if hue { pts.iter().all(|p| (p[1] - 0.5).abs() < 1e-6) } else { pts.iter().all(|p| (p[0] - p[1]).abs() < 1e-6) };
            let (pts, to) = (cv.get(kind), next.get(kind));
            let moves = far != 0.0 && pts != to;
            if share <= 0.0 || still(pts) && (!moves || still(to)) {
                return -1;
            }
            let off = o.curves.len() as i32;
            let bake = |pts: &Curve| match (hue, still(pts)) {
                (true, true) => vec![0.5; HCURVE_N],
                (true, false) => bake_curve(pts, HCURVE_N, periodic, Some(0.5)),
                (false, true) => (0..CURVE_N).map(|i| i as f32 / (CURVE_N - 1) as f32).collect(),
                (false, false) => bake_curve(pts, CURVE_N, false, None),
            };
            let mut v = bake(pts);
            if moves {
                v.iter_mut().zip(bake(to)).for_each(|(a, b)| *a += (b - *a) * far)
            }
            // a share of the curve: that far from the straight line towards it
            if share < 1.0 {
                let top = (v.len() - 1) as f32;
                v.iter_mut().enumerate().for_each(|(i, y)| *y = i as f32 / top + (*y - i as f32 / top) * share);
            }
            // (after the last value comes the first one again: two neighbours are read at once wherever they lie)
            let again = v[0];
            o.curves.extend(v);
            if hue && periodic {
                o.curves.push(again)
            }
            off
        };
        use CurveKind::*;
        u.curve_a = [put(Y, false, false, share[0]), put(R, false, false, share[1]), put(G, false, false, share[2]), put(B, false, false, share[3])];
        u.curve_b = [put(HueHue, true, true, 1.0), put(HueSat, true, true, 1.0), put(HueLum, true, true, 1.0), put(LumSat, true, false, 1.0)];
        u.curve_c = [put(SatSat, true, false, 1.0), put(SatLum, true, false, 1.0), zone_table, n.params.i(s, np::KEY_COMBINE, t)];
        if let Some(x) = crate::warp::bake(n, t, &OK_CONES.mul(&space.gamut.to(Gamut::Rec709)), &mut o.curves, &mut o.warnings) {
            f |= fl::WARP;
            u.spare = x
        }
        if let Some(at) = crate::slice::bake(n, t, &OK_CONES.mul(&space.gamut.to(Gamut::Rec709)), &mut o.curves) {
            f |= fl::SLICE;
            u.mixer[3][0] = at as f32;
            u.mixer[3][1] = n.params.b(s, np::SLICE_EVEN, t) as u8 as f32
        }
        if u.curve_a[0] >= 0 {
            f |= fl::CURVE_Y
        }
        if u.curve_a[1..].iter().any(|x| *x >= 0) {
            f |= fl::CURVE_RGB
        }
        if u.curve_b.iter().chain(&u.curve_c[..2]).any(|x| *x >= 0) {
            f |= fl::HUECURVES;
            if n.params.b(s, np::HUE_BRIGHT, t) {
                f |= fl::BRIGHT
            }
        }
        if n.params.b(s, np::QUAL_ON, t) {
            f |= fl::QUAL;
            if n.params.b(s, np::QUAL_SEEN, t) {
                f |= fl::SEEN
            }
            u.qual = [g(np::QUAL_HUE), g(np::QUAL_SAT), g(np::QUAL_LUM), g(np::QUAL_R), g(np::QUAL_G), g(np::QUAL_B), g(np::QUAL_CLEAN)];
            u.lut_info[3] = n.params.i(s, np::QUAL_MODE, t) as f32;
            if n.params.i(s, np::QUAL_MODE, t) == 3 {
                volume_key(n, t, space, &mut u, o);
                // (nothing else may be set: the node does something)
                if u.qual[2][3] > 0.0 {
                    f |= fl::SAT
                }
            }
            u.win[2] = n.params.b(s, np::QUAL_INVERT, t) as u32;
        }
        u.key = [v(np::KEY_GAIN), v(np::KEY_OFFSET), n.params.b(s, np::KEY_INVERT, t) as u8 as f32, v(np::MIX)];
        f |= windows(n, t, aspect, picture, &mut u, o);
    }
    // (a share of the mix, which may have keys)
    let strength = if n.kind == NodeType::Corrector && !n.lut.is_empty() { (n.params.f(s, np::LUT_INTENSITY, t) / 100.0).clamp(0.0, 1.0) } else { 1.0 };
    if !n.lut.is_empty() && n.lut_mix * strength > 0.0 {
        match store.texture(&n.lut).and_then(|t| lut_slot(&mut o.luts, t)) {
            Ok(slot) => {
                f |= fl::LUT;
                u.lut_info[0] = slot as f32;
                u.lut_info[1] = (n.lut_mix * strength).clamp(0.0, 1.0);
            }
            Err(e) => o.warnings.push(format!("LUT {}: {e:#}", n.lut)),
        }
    }
    if u.key[3] <= 0.0 {
        f = 0
    }
    if f & (fl::CONTRAST | fl::CURVE_Y | fl::CURVE_RGB) != 0 {
        let mut c = space.tf.encode(0.18 * (end as f64).exp2()) as f32;
        let curve = |at: i32, x: f32| {
            let p = x * (CURVE_N - 1) as f32;
            let i = (p.max(0.0) as usize).min(CURVE_N - 2);
            match o.curves.get(at.max(0) as usize + i..) {
                Some([a, b, ..]) if at >= 0 => a + (b - a) * (p - i as f32),
                _ => x,
            }
        };
        if f & fl::CONTRAST != 0 {
            c = (c - u.tone[1]) * u.tone[0] + u.tone[1]
        }
        c = curve(u.curve_a[0], c);
        c = u.curve_a[1..].iter().map(|a| curve(*a, c)).sum::<f32>() / 3.0;
        end = (space.tf.decode(c as f64).max(1e-4) / 0.18).log2().clamp(-4.0, 18.0) as f32
    }
    (u, f, end)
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
fn windows(n: &Node, t: Time, aspect: f32, picture: Option<[f64; 9]>, u: &mut NodeU, o: &mut Compiled) -> u32 {
    let first = o.wins.len() as u32;
    for w in n.windows.iter().filter(|w| !w.disabled) {
        if w.kind == WindowType::Matte {
            matte(w, t, aspect, o)
        } else if let Some(x) = window(w, t, aspect, picture, &mut o.pts) {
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
        o.matte_files.push(crate::mattes::Request { outline: w.outline.clone(), soft: (soft[0] + soft[1]) * 0.5, fine: crate::fx::spatial::Finesse::of_outline(p, t), paint: w.paint.clone(), win: o.wins.len() })
    }
    o.wins.push(u)
}
fn window(w: &Window, t: Time, aspect: f32, picture: Option<[f64; 9]>, pts: &mut Vec<[f32; 2]>) -> Option<WinU> {
    let picture = picture.filter(|_| w.on_picture > 0.0).map(Mat3);
    let aspect = if picture.is_some() { w.on_picture } else { aspect };
    // (where a photo fills the frame there is nothing to be found back)
    let picture = picture.filter(|m| (0..9).any(|i| (m.0[i] / m.0[8] - Mat3::ID.0[i]).abs() > 1e-6));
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
        let points = w.points_at(t);
        let poly: Vec<[f32; 2]> = if w.kind == WindowType::Polygon { points.into_owned() } else { flatten_bezier(&points) };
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
    let tilted = tracked.warp(aspect as f64).map(|m| {
        let back = m.inverse();
        let c = [(tracked.center[0] + tracked.pose.pos[0]) / aspect as f64, tracked.center[1] + tracked.pose.pos[1], 1.0];
        let k = back.apply(m.apply(c))[2];
        Mat3(back.0.map(|x| x / k))
    });
    // of the picture: from the frame onto it (one before it in front of the camera, where its middle is seen)
    let back = match (tilted, picture) {
        (t, Some(p)) => {
            let k = p.inverse().apply([0.5, 0.5, 1.0])[2];
            let p = Mat3(p.0.map(|x| x * k));
            Some(t.map_or(p, |t| t.mul(&p)))
        }
        (t, None) => t,
    };
    if let Some(back) = back {
        let v = back.0.map(|x| x as f32);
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
/// What a node has, for the program that is compiled for it (`S_…` in layer.metal): its structure, not its values.
fn shape(u: &NodeU, wins: &[WinU]) -> u32 {
    let some = |b: bool, bit: u32| u32::from(b) << bit;
    let hue = u.curve_b.iter().chain(&u.curve_c[..2]).enumerate().fold(0, |s, (k, x)| s | some(*x >= 0, k as u32));
    let rgb = u.curve_a[1..].iter().enumerate().fold(0, |s, (k, x)| s | some(*x >= 0, 6 + k as u32));
    let zones = some(u.curve_c[2] >= 0, 9) | some(u.log_range[3] > 0.0, 10);
    let key = (u.lut_info[3] as u32 & 3) << 11 | (u.curve_c[3].clamp(0, 7) as u32) << 13;
    let own = wins.get(u.win[0] as usize..(u.win[0] + u.win[1]) as usize).unwrap_or(&[]);
    // (a polygon and a mask are loops and pictures, a tilted one has a matrix)
    let plain = own.iter().all(|w| matches!(w.a[0], 0 | 1 | 4) && w.a[2] >> 1 == 0);
    let are = match own {
        [w] if plain => [1, 2, 0, 0, 3][w.a[0] as usize],
        [_, ..] if plain => 4,
        _ => 0,
    };
    let first = if own.is_empty() { 0 } else { u.win[0].min(31) };
    hue | rgb | zones | key | are << 16 | first << 19 | some(u.key == [1.0, 0.0, 0.0, 1.0], 24)
}
impl Compiled {
    /// What the nodes of these operations have, one by one; 0 for those that have none.
    pub(crate) fn shapes(&self, ops: &[[u32; 4]]) -> Vec<u32> {
        let of = |o: &[u32; 4]| matches!(o[0] & 255, 0 | 5 | 8).then(|| self.nodes.get((o[0] >> 8) as usize)).flatten();
        ops.iter().map(|o| of(o).map_or(0, |u| shape(u, &self.wins))).collect()
    }
    /// Specialized MSL for the program.
    pub fn jit_source(&self) -> String {
        jit_stage(&self.ops, &self.shapes(&self.ops), &[])
    }
}
/// Specialized MSL for a program: literal feature flags and shapes let the compiler drop everything unused.
pub(crate) fn jit_stage(ops: &[[u32; 4]], shapes: &[u32], stores: &[u32]) -> String {
    let mut s = String::from(
        "#define JIT_GRADE 1\ninline float4 grade_program(thread float4* r, float2 uv, constant LayerU& u, constant NodeU* nodes, constant OpU* ops, uint tfk, constant WinU* wins, constant float2* pts, constant float* cv, array<texture3d<float>, 8> luts IMG_PARAM) {\n",
    );
    let mut last = 0;
    for (op, shape) in ops.iter().zip(shapes) {
        last = op[2] & 15;
        s += &format!(
            "  r[{last}] = run_op(uint4({}u, {}u, {}u, {}u), {shape}u, r, uv, u, nodes, tfk, wins, pts, cv, luts IMG_ARG);\n",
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
            let whole = Some(spatial(&x, Time::ZERO)).filter(|s| s.own_temporal()).map_or(0, |s| s.nr_frames.clamp(0, 3));
            assert_eq!(looks_around(&x, Time::ZERO), whole, "{l} {c} {n}");
            x.params.add_key(s, "nr_t_luma", Keyframe::new(Time::ZERO, 0.0)).unwrap();
            x.params.add_key(s, "nr_t_luma", Keyframe::new(Time::SECOND, 40.0)).unwrap();
            for t in [Time::ZERO, Time::SECOND / 2, Time::SECOND] {
                let whole = Some(spatial(&x, t)).filter(|s| s.own_temporal()).map_or(0, |s| s.nr_frames.clamp(0, 3));
                assert_eq!(looks_around(&x, t), whole);
            }
        }
    }
}
