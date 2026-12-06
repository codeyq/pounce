//! Kernels of compositions: pixel operations that follow each other become one compute kernel (generated source that calls the functions of
//! `comp.metal`). While it is compiled, the same functions run one after the other and draw the same picture, to the bit.
use super::ir::*;
use crate::*;

pub(crate) const LIB: &str = concat!(include_str!("comp.metal"), include_str!("more.metal"));
const NODES: &str = include_str!("nodes.metal");
/// Pictures one kernel reads, operations it has.
pub(crate) const MAX_LEAVES: usize = 14;
pub(crate) const MAX_OPS: usize = 48;

/// name, inputs, numbers, position, constants
pub(super) type Def = (&'static str, usize, bool, bool, usize);
pub(crate) const OPS: &[Def] = &[
    ("px_decode", 1, true, false, 1),
    ("px_encode", 1, true, false, 1),
    ("px_opaque", 1, false, false, 0),
    ("px_finite", 1, false, false, 0),
    ("px_a2m", 1, false, false, 0),
    ("px_one", 0, true, false, 0),
    ("px_mlevel", 1, true, false, 0),
    ("px_mscale", 1, true, false, 0),
    ("px_combine", 2, false, false, 1),
    ("px_max", 2, false, false, 0),
    ("px_mix", 3, false, false, 0),
    ("px_rect", 0, true, true, 0),
    ("px_ellipse", 0, true, true, 0),
    ("px_ramp", 0, true, true, 0),
    ("px_channel", 1, true, false, 1),
    ("px_range", 1, true, false, 1),
    ("px_color", 0, true, false, 0),
    ("px_gradient", 0, true, true, 1),
    ("px_noise", 0, true, true, 1),
    ("px_merge", 2, true, false, 3),
    ("px_dissolve", 2, true, false, 0),
    ("px_scale", 1, true, false, 0),
    ("px_lighter", 2, false, false, 0),
    ("px_alpha", 2, true, false, 1),
    ("px_mul", 1, false, false, 0),
    ("px_div", 1, false, false, 0),
    ("px_channels", 2, true, false, 5),
    ("px_crop", 1, true, true, 0),
    ("px_letterbox", 1, true, true, 0),
    ("px_gain", 1, true, false, 2),
    ("px_matrix", 1, true, false, 1),
    ("px_log", 1, false, false, 1),
    ("px_despill", 1, true, false, 1),
    ("px_key_luma", 1, true, false, 1),
    ("px_key_chroma", 1, true, false, 1),
    ("px_key_volume", 1, true, false, 1),
    ("px_key_ultra", 1, true, false, 0),
    ("px_key_diff", 2, true, false, 1),
    ("px_wrap", 4, true, false, 1),
    ("px_edge", 2, true, false, 0),
    ("px_solid", 1, true, false, 0),
    ("px_view", 1, true, false, 0),
    ("px_background", 0, true, true, 2),
    ("px_plasma", 0, true, true, 0),
    ("px_fractal", 0, true, true, 1),
    ("px_sky", 0, true, true, 1),
    ("px_pattern", 0, true, true, 1),
    ("px_grain", 1, true, true, 1),
    ("px_depth", 1, true, false, 1),
    ("px_relight", 2, true, false, 3),
    ("px_weave", 2, false, true, 1),
    ("px_fog", 2, true, false, 1),
    ("px_position", 1, true, false, 2),
];
pub(crate) fn def(name: &str) -> Option<&'static Def> {
    OPS.iter().find(|d| d.0 == name)
}
/// A call; `lit`: how the constants are written.
fn call(d: &Def, ins: &[String], u: &str, lit: impl Fn(usize) -> String) -> String {
    let mut a: Vec<String> = ins.to_vec();
    if d.2 {
        a.push(u.into())
    }
    if d.3 {
        a.push("p".into())
    }
    a.extend((0..d.4).map(lit));
    format!("{}({})", d.0, a.join(", "))
}
fn head() -> String {
    format!("{}\n{}\n{LIB}\n", pn_color::MSL, compose::BOUND)
}
/// Before what is drawn at one time by a kernel and at another one operation after the other: each operation gives the same bits, whatever stands around it.
/// (Otherwise the compiler joins operations that follow each other in a kernel, and they round elsewhere.)
const SAME: &str = "#pragma METAL fp math_mode(safe)\n#pragma METAL fp contract(on)\n";
/// What one kernel does, without its numbers.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Step {
    /// The picture of a leaf at this pixel.
    Read(usize),
    /// A leaf through homographies: (leaf, edge, filter, maps, taps).
    Sample(usize, i32, i32, usize, usize),
    Px(Px, Vec<usize>),
    Zero,
}
#[derive(Clone, Debug, Default)]
pub(crate) struct Program {
    pub steps: Vec<Step>,
    pub leaves: usize,
    /// First row of each step's numbers.
    pub rows: Vec<usize>,
}
impl Program {
    pub fn key(&self) -> u64 {
        hash64(format!("{:?} {} {:?}", self.steps, self.leaves, self.rows).as_bytes(), 0x6b65_726e)
    }
    pub fn source(&self) -> String {
        let mut s = format!("{SAME}{}", head());
        s.push_str("kernel void cp_main(texture2d<float, access::write> o [[texture(0)]], ");
        for i in 0..self.leaves {
            s.push_str(&format!("texture2d<float> t{i} [[texture({})]], ", 4 + i))
        }
        s.push_str("constant float4* u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {\n    float2 p = float2(g) + 0.5f + u[0].xy; (void)p;\n");
        for (i, (x, row)) in self.steps.iter().zip(&self.rows).enumerate() {
            let e = match x {
                Step::Zero => "float4(0)".into(),
                Step::Read(t) => format!("rd(t{t}, g, u + {row})"),
                Step::Sample(t, edge, filt, n, taps) => format!("xf(t{t}, u + {row}, p, {edge}, {filt}, {n}, {taps})"),
                Step::Px(px, ins) => match def(px.name) {
                    Some(d) => {
                        call(d, &ins.iter().map(|i| format!("r{i}")).collect::<Vec<_>>(), &format!("u + {row}"), |k| px.lits[k].to_string())
                    }
                    None => "float4(0)".into(),
                },
            };
            s.push_str(&format!("    float4 r{i} = {e};\n"))
        }
        s.push_str(&format!("    o.write(finite4(r{}), g);\n}}\n", self.steps.len().saturating_sub(1)));
        s
    }
}
/// Every operation as a kernel of its own, constants in buffer 2. The last of them says whether what it gives is read on as it is (`Program::source` has
/// finite numbers only at its end).
fn single_source() -> String {
    let mut s = format!("{SAME}{}inline float4 ended(float4 c, constant int* l) {{ return l[7] ? c : finite4(c); }}\n", head());
    for d in OPS {
        s.push_str(&format!("kernel void one_{}(texture2d<float, access::write> o [[texture(0)]], ", d.0));
        for i in 0..d.1 {
            s.push_str(&format!("texture2d<float> t{i} [[texture({})]], ", 4 + i))
        }
        s.push_str("constant float4* u [[buffer(0)]], constant int* l [[buffer(2)]], uint2 g [[thread_position_in_grid]]) { float2 p = float2(g) + 0.5f + u[0].xy; (void)p; (void)l; ");
        let ins: Vec<String> = (0..d.1).map(|i| format!("rd(t{i}, g, u + {})", 1 + i)).collect();
        s.push_str(&format!("o.write(ended({}, l), g); }}\n", call(d, &ins, &format!("u + {}", 1 + d.1), |k| format!("l[{k}]"))))
    }
    s.push_str("kernel void one_xf(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4* u [[buffer(0)]], constant int* l [[buffer(2)]], uint2 g [[thread_position_in_grid]]) { o.write(ended(xf(t, u + 1, float2(g) + 0.5f + u[0].xy, l[0], l[1], l[2], l[3]), l), g); }\n");
    s.push_str("kernel void one_copy(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4* u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { o.write(rd(t, g, u + 1), g); }\n");
    s.push_str("kernel void one_tile(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t [[texture(4)]], constant float4* u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) { int2 q = int2(g) + int2(u[1].xy); if (all(q >= int2(u[2].xy)) && all(q < int2(u[2].zw))) o.write(t.read(uint2(q)), g); }\n");
    s
}
/// The kernels of nodes that look around themselves.
pub(crate) fn nodes() -> Result<Lib> {
    static L: OnceLock<Lib> = OnceLock::new();
    if let Some(l) = L.get() {
        return Ok(l.clone());
    }
    let l = gpu().compile("comp.nodes", &format!("{}{NODES}", head()))?;
    Ok(L.get_or_init(|| l).clone())
}
/// What the compiler is given of a checked program (`pixel_code`).
pub(crate) fn custom_source(p: &pn_model::pixel_code::Program) -> String {
    let body = p.msl();
    format!(
        "{}{NODES}\nkernel void cx_main(texture2d<float, access::write> o [[texture(0)]], texture2d<float> t0 [[texture(4)]], texture2d<float> t1 [[texture(5)]], texture2d<float> t2 [[texture(6)]], constant float4* u [[buffer(0)]], uint2 g [[thread_position_in_grid]]) {{\n    float2 p = float2(g) + 0.5f + u[0].xy; CX w; w.frame_px = u[7].xy; w.size = u[7].zw; w.at = p / u[7].xy; w.time = u[8].x; w.frame = u[8].y; w.luma = u[9].xyz; w.u = u + 10; int2 q = int2(floor(p));\n    w.p0 = kn_at(t0, u + 1, q, 0); w.p1 = kn_at(t1, u + 3, q, 0); w.p2 = kn_at(t2, u + 5, q, 0);\n    float4 out = float4(0);\n{body}    o.write(finite4(float4(out.rgb, saturate(out.a))), g);\n}}\n",
        head()
    )
}
/// The kernel of a checked program (`pixel_code`): made once for what it does, whatever its values are. Only what may be compiled here comes here
/// (`code_here`, asked where the node is built).
pub(crate) fn custom(p: &pn_model::pixel_code::Program) -> Result<ComputePso> {
    static KEPT: pn_gpu::Kept<Mutex<HashMap<u64, ComputePso>>> = pn_gpu::Kept::new();
    let body = p.msl();
    let key = hash64(body.as_bytes(), 0x6375_7374);
    let kept = KEPT.get_or_init(Default::default);
    if let Some(k) = kept.lock().get(&key) {
        return Ok(k.clone());
    }
    let _s = perf::scope("comp.compile");
    let _c = perf::scope("comp.custom.compile");
    let src = custom_source(p);
    let k = gpu().compile("comp.custom", &src).and_then(|l| gpu().compute_pipeline(&l, "cx_main", &[]))?;
    let mut m = kept.lock();
    if m.len() >= 256 {
        m.clear()
    }
    m.insert(key, k.clone());
    Ok(k)
}
pub(crate) fn single() -> Result<Lib> {
    static L: OnceLock<Lib> = OnceLock::new();
    if let Some(l) = L.get() {
        return Ok(l.clone());
    }
    let l = gpu().compile("comp.single", &single_source())?;
    Ok(L.get_or_init(|| l).clone())
}
#[derive(Default)]
struct State {
    /// None: does not compile, it stays in single operations.
    ready: HashMap<u64, Option<ComputePso>>,
    busy: HashSet<u64>,
}
static KERNELS: pn_gpu::Kept<Mutex<State>> = pn_gpu::Kept::new();
fn kernels() -> &'static Mutex<State> {
    KERNELS.get_or_init(Default::default)
}
fn make(p: &Program) -> Option<ComputePso> {
    let _s = perf::scope("comp.compile");
    let r = gpu().compile("comp.kernel", &p.source()).and_then(|l| gpu().compute_pipeline(&l, "cp_main", &[]));
    r.map_err(|e| loge!("render", "a kernel of a composition does not compile, it runs one operation at a time: {e:#}")).ok()
}
/// The kernel of a program; None: not there (yet). `wait`: as long as it takes.
pub(crate) fn kernel(p: &Program, wait: bool) -> Option<ComputePso> {
    let key = p.key();
    let m = kernels();
    if let Some(k) = m.lock().ready.get(&key) {
        return k.clone();
    }
    if wait {
        let k = make(p);
        m.lock().ready.insert(key, k.clone());
        return k;
    }
    if m.lock().busy.insert(key) {
        let p = p.clone();
        sys::spawn("pounce.comp.jit", sys::Qos::UserInitiated, move || {
            let k = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| make(&p))).unwrap_or(None);
            let mut s = kernels().lock();
            s.ready.insert(key, k);
            s.busy.remove(&key);
        });
    }
    None
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_operation_compiles() {
        single().unwrap();
        nodes().unwrap();
    }
}
