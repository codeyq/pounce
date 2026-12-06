//! Both eyes of a timeline in one picture (`RenderOpts::eye` 3 and more): beside each other, above each other, as an anaglyph, as their difference; and the
//! floating window of an eye. Of finished pictures, in the codes of their output: what is put together is what each eye shows alone.
use crate::*;
use bytemuck::{Pod, Zeroable};

const SOURCE: &str = "#include <metal_stdlib>
using namespace metal;
struct EyesU { uint4 a; float4 b; };
// a.x: how (3 beside, 4 above, 5 anaglyph, 6 difference); a.yz: where the part that is drawn lies in the whole picture; a.w: width (3) or height (4) of an eye.
// b.x: alpha where neither eye is
kernel void together(texture2d<float, access::read> l [[texture(0)]], texture2d<float, access::read> r [[texture(1)]], texture2d<float, access::write> dst [[texture(2)]],
                     constant EyesU& u [[buffer(0)]], uint2 p [[thread_position_in_grid]]) {
    if (p.x >= dst.get_width() || p.y >= dst.get_height()) return;
    uint2 q = p + u.a.yz;
    float4 c = float4(0, 0, 0, u.b.x);
    if (u.a.x == 3) {
        if (q.x < u.a.w) { if (q.x < l.get_width() && q.y < l.get_height()) c = l.read(q); }
        else { uint2 e = uint2(q.x - u.a.w, q.y); if (e.x < r.get_width() && e.y < r.get_height()) c = r.read(e); }
    } else if (u.a.x == 4) {
        if (q.y < u.a.w) { if (q.x < l.get_width() && q.y < l.get_height()) c = l.read(q); }
        else { uint2 e = uint2(q.x, q.y - u.a.w); if (e.x < r.get_width() && e.y < r.get_height()) c = r.read(e); }
    } else if (q.x < l.get_width() && q.y < l.get_height()) {
        float4 a = l.read(q), b = r.read(q);
        c = u.a.x == 5 ? float4(a.r, b.g, b.b, max(a.a, b.a)) : float4(saturate(0.5f + (a.rgb - b.rgb) * 0.5f), 1);
    }
    dst.write(c, p);
}
// a.x: the eye (1: black at the left border, 2: at the right one); a.yz as above; a.w: height of the frame. b.xy: shares of the width at the top and at the
// bottom, b.z: black as the output codes it, b.w: width of the frame. Of a pixel the part beyond the line is black.
kernel void window(texture2d<float, access::read> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], constant EyesU& u [[buffer(0)]],
                   uint2 p [[thread_position_in_grid]]) {
    if (p.x >= dst.get_width() || p.y >= dst.get_height()) return;
    float2 q = float2(p + u.a.yz) + 0.5f;
    float edge = mix(u.b.x, u.b.y, q.y / float(u.a.w)) * u.b.w;
    float x = u.a.x == 1 ? q.x : u.b.w - q.x;
    float k = saturate(edge - x + 0.5f);
    float4 c = src.read(p);
    dst.write(float4(mix(c.rgb, float3(u.b.z), k), mix(c.a, 1.0f, k)), p);
}
";
#[repr(C)]
#[derive(Copy, Clone, Pod, Zeroable)]
struct EyesU {
    a: [u32; 4],
    b: [f32; 4],
}
fn lib() -> Result<&'static Lib> {
    static L: OnceLock<Lib> = OnceLock::new();
    match L.get() {
        Some(l) => Ok(l),
        None => {
            let l = gpu().compile("eyes", SOURCE)?;
            Ok(L.get_or_init(|| l))
        }
    }
}
fn pass(cmd: &mut Cmd, name: &'static str, src: &[&Tex], dst: &Tex, u: EyesU) -> Result<()> {
    let pso = gpu().compute_pipeline(lib()?, name, &[])?;
    cmd.compute(name, |e| {
        e.pipeline(&pso);
        for (i, t) in src.iter().enumerate() {
            e.tex(i, t)
        }
        e.tex(src.len(), dst);
        e.data(0, &[u]);
        e.dispatch(dst.width() as usize, dst.height() as usize)
    });
    Ok(())
}
/// Where the part of the frame that is drawn begins.
fn from(plan: &Plan) -> [u32; 2] {
    plan.opts.cut.map_or([0, 0], |c| [c[0], c[1]])
}
/// Both eyes, each as it is drawn alone, put together into `target`.
pub(crate) fn render(r: &Renderer, cmd: &mut Cmd, plan: &Plan, two: &[Plan; 2], frames: &dyn Frames, target: &Tex, q: &Queue) -> Result<RenderInfo> {
    let f = target.format();
    let mut info = RenderInfo { complete: true, jit: true, ..Default::default() };
    let mut eyes = vec![];
    for e in two {
        let (w, h) = e.size();
        let t = q.texture(w, h, f);
        let i = r.render(cmd, e, frames, &t, q)?;
        info.complete &= i.complete;
        info.jit &= i.jit;
        info.layers += i.layers;
        info.passes += i.passes;
        info.kept += i.kept;
        info.from_disk += i.from_disk;
        info.nodes_made += i.nodes_made;
        info.interpreted += i.interpreted;
        info.warnings.extend(i.warnings);
        info.undrawn.extend(i.undrawn);
        info.lacks.extend(i.lacks);
        eyes.push(t);
    }
    target.set_beyond(eyes[0].beyond());
    let [x, y] = from(plan);
    let half = match plan.opts.eye {
        3 => two[0].opts.w,
        4 => two[0].opts.h,
        _ => 0,
    };
    let u = EyesU { a: [plan.opts.eye as u32, x, y, half], b: [if plan.opts.transparent { 0.0 } else { 1.0 }, 0.0, 0.0, 0.0] };
    let out = if target.writable() { target.clone() } else { q.texture(target.width(), target.height(), f) };
    pass(cmd, "together", &[&eyes[0], &eyes[1]], &out, u)?;
    if !out.ptr_eq(target) {
        cmd.copy(&out, target)
    }
    info.passes += 1;
    Ok(info)
}
/// The floating window of an eye over its finished picture: `w` shares of the width at the top and at the bottom.
pub(crate) fn window(cmd: &mut Cmd, plan: &Plan, target: &Tex, q: &Queue, w: [f32; 2]) -> Result<()> {
    let [x, y] = from(plan);
    let black = plan.out.tf.encode(0.0) as f32;
    let u = EyesU { a: [plan.opts.eye as u32, x, y, plan.opts.h], b: [w[0], w[1], black, plan.opts.w as f32] };
    let out = q.texture(target.width(), target.height(), target.format());
    pass(cmd, "window", &[target], &out, u)?;
    cmd.copy(&out, target);
    Ok(())
}
