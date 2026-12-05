//! Transparent pictures as encoders take them: colours are straight or premultiplied, alpha is a plane of its own.
use pn_base::*;
use pn_gpu::*;
use std::sync::OnceLock;

const SOURCE: &str = "#include <metal_stdlib>
using namespace metal;
kernel void straighten(texture2d<float, access::read> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], uint2 p [[thread_position_in_grid]]) {
    float4 c = src.read(p);
    float a = saturate(c.a);
    // where nothing is there is no colour
    dst.write(float4(a > 1.0 / 65535.0 ? c.rgb / a : float3(0.0), a), p);
}
kernel void coverage(texture2d<float, access::read> src [[texture(0)]], texture2d<float, access::write> dst [[texture(1)]], uint2 p [[thread_position_in_grid]]) {
    dst.write(float4(saturate(src.read(p).a)), p);
}
";
fn lib() -> Result<&'static Lib> {
    static L: OnceLock<Lib> = OnceLock::new();
    match L.get() {
        Some(l) => Ok(l),
        None => {
            let l = gpu().compile("alpha", SOURCE)?;
            Ok(L.get_or_init(|| l))
        }
    }
}
fn pass(cmd: &mut Cmd, name: &'static str, src: &Tex, dst: &Tex) -> Result<()> {
    let pso = gpu().compute_pipeline(lib()?, name, &[])?;
    cmd.compute(name, |e| {
        e.pipeline(&pso);
        e.tex(0, src);
        e.tex(1, dst);
        e.dispatch(dst.width() as usize, dst.height() as usize)
    });
    Ok(())
}
/// A premultiplied picture with straight colours.
pub fn straighten(cmd: &mut Cmd, q: &Queue, src: &Tex) -> Result<Tex> {
    let t = q.texture(src.width(), src.height(), fmt::RGBA16F);
    pass(cmd, "straighten", src, &t)?;
    t.set_beyond(src.beyond());
    Ok(t)
}
/// The alpha of a picture as a plane of an encoder buffer ('s4as', 'v0a8').
pub fn to_plane(cmd: &mut Cmd, src: &Tex, dst: &NewPixelBuffer, plane: usize) -> Result<()> {
    let f = PixelBuffer::plane_format(dst.format(), plane).with_context(|| format!("'{}' has no alpha plane", fourcc_str(dst.format())))?;
    pass(cmd, "coverage", src, &dst.texture(plane, f)?)
}
